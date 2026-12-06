//! Layer 1 highlight vision: native Windows OCR (`Windows.Media.Ocr`) over
//! sampled keyframes to detect universal transient gameplay-event text
//! (eliminations, knocks, headshots, shield breaks, goals, victories) and
//! non-gameplay overlays (spectating, death screens, menus, matchmaking).

use super::{Cancel, Result, check_cancel};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, mpsc};

const OCR_WIDTH: u32 = 1600;
const OCR_HEIGHT: u32 = 900;
const OCR_FRAME_BYTES: usize = (OCR_WIDTH as usize) * (OCR_HEIGHT as usize);
const OCR_WORKERS: usize = 4;
const OCR_MIN_STEP_SECONDS: f64 = 0.95;
const BIN_SECONDS: f64 = 0.1;
const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Negative non-gameplay overlay/death/spectator/menu phrases (checked first).
const NEGATIVE_OVERLAY_PHRASES: &[&str] = &[
    "SPECTATING",
    "SPECTATE",
    "ELIMINATED BY",
    "KILLED BY",
    "KNOCKED BY",
    "DOWNED BY",
    "YOU PLACED",
    "YOU DIED",
    "RUN ENDED",
    "MATCH OVER",
    "GAME OVER",
    "MISSION FAILED",
    "ROUND LOST",
    "FINDING NEXT MATCH",
    "SEARCHING FOR MATCH",
    "MATCHMAKING",
    "BUY PHASE",
    "COMBAT REPORT",
    "PLAY AGAIN",
    "RETURN TO LOBBY",
    "BACK TO LOBBY",
    "REPORT PLAYER",
    "WAITING FOR PLAYERS",
    "MAIN MENU",
    "RESUME GAME",
    "QUIT TO DESKTOP",
    "EXIT TO MENU",
    "KEYBINDS",
];

/// High-confidence transient gameplay-event phrases across genres.
const POSITIVE_STRONG_PHRASES: &[&str] = &[
    "ELIMINATED",
    "ELIMINATION",
    "KNOCKED",
    "ENEMY DOWNED",
    "DOWNED",
    "HEADSHOT",
    "KILL CONFIRMED",
    "DOUBLE KILL",
    "TRIPLE KILL",
    "QUADRA KILL",
    "PENTA KILL",
    "MULTI KILL",
    "MULTIKILL",
    "MEGA KILL",
    "ULTRA KILL",
    "MONSTER KILL",
    "FIRST BLOOD",
    "KILLING SPREE",
    "RAMPAGE",
    "UNSTOPPABLE",
    "GODLIKE",
    "TEAM WIPE",
    "SQUAD WIPE",
    "WIPEOUT",
    "VICTORY ROYALE",
    "VICTORY",
    "CHAMPION",
    "YOU WIN",
    "FLAWLESS",
    "ROUND WON",
    "BOSS DEFEATED",
    "GREAT ENEMY FELLED",
    "LEGEND FELLED",
    "DEMIGOD FELLED",
    "PREY SLAUGHTERED",
    "KNOCKOUT",
    "FATALITY",
    "CHECKMATE",
    "EPIC SAVE",
    "NEW RECORD",
    "PERSONAL BEST",
];

/// Moderate-confidence transient combat/score phrases.
const POSITIVE_MEDIUM_PHRASES: &[&str] = &[
    "SHIELD CRACKED",
    "SHIELD BROKEN",
    "ARMOR BROKEN",
    "TAKEDOWN",
    "FINISHER",
    "EXECUTION",
    "LONGSHOT",
    "ONE SHOT",
    "NOSCOPE",
    "COLLATERAL",
    "REVENGE",
    "SHUTDOWN",
    "PLANTED",
    "DEFUSED",
    "CAPTURED",
    "CLUTCH",
    "SCORED",
    "CRITICAL",
    "ASSIST",
    "SAVED",
];

/// Whole-word-only short gameplay tokens (preventing substring false matches
/// like `SKILL` -> `KILL` or OCR fragments like `PLACE` -> `ACE`).
const POSITIVE_STRONG_WORDS: &[&str] = &["GOAL", "CLUTCH"];
const POSITIVE_MEDIUM_WORDS: &[&str] = &["KILL", "CRIT", "CRACKED"];

/// Transient score/XP popup tokens (e.g. `+100`, `+200`, `+500`, `+1000`).
const POSITIVE_SCORE_TOKENS: &[&str] = &[
    "+100", "+150", "+200", "+250", "+300", "+400", "+500", "+600", "+750", "+800", "+1000",
    "+1200", "+1500", "+2000",
];

#[derive(Clone, Debug, Default)]
pub(crate) struct OcrTimeline {
    /// Positive transient gameplay event impulse per 0.1 s bin (`0.0..=2.0`).
    pub event_signal: Vec<f32>,
    /// True on bins where OCR read a death/spectator/menu overlay.
    pub negative_overlay: Vec<bool>,
}

#[derive(Clone, Debug)]
struct FrameOcrMatch {
    time_sec: f64,
    negative_tag: Option<&'static str>,
    strong_tags: Vec<&'static str>,
    medium_tags: Vec<&'static str>,
}

/// Scan keyframes across `[range_start, range_start + duration]` with native
/// Windows OCR (`Windows.Media.Ocr`) using a bounded worker pool.
/// Returns `Ok(None)` gracefully if Windows OCR is unavailable on the host.
#[allow(clippy::too_many_arguments)]
pub(crate) fn scan_video_ocr(
    ffmpeg: &Path,
    path: &Path,
    video_stream: u32,
    range_start: f64,
    duration: f64,
    total_bins: usize,
    low_priority: bool,
    cancel: &Cancel,
) -> Result<Option<OcrTimeline>> {
    check_cancel(cancel)?;
    // Quick availability probe before spawning FFmpeg.
    if platform_windows::OcrSession::new().is_none() {
        return Ok(None);
    }

    let frames = decode_and_ocr_keyframes(
        ffmpeg,
        path,
        video_stream,
        range_start,
        duration,
        low_priority,
        cancel,
        true,
    )
    .or_else(|_| {
        decode_and_ocr_keyframes(
            ffmpeg,
            path,
            video_stream,
            range_start,
            duration,
            low_priority,
            cancel,
            false,
        )
    })?;

    if frames.is_empty() {
        return Ok(None);
    }
    Ok(Some(build_ocr_timeline(&frames, total_bins)))
}

#[allow(clippy::too_many_arguments)]
fn decode_and_ocr_keyframes(
    ffmpeg: &Path,
    path: &Path,
    video_stream: u32,
    range_start: f64,
    duration: f64,
    low_priority: bool,
    cancel: &Cancel,
    use_d3d11va: bool,
) -> Result<Vec<FrameOcrMatch>> {
    use std::os::windows::process::CommandExt;
    check_cancel(cancel)?;

    let mut args = vec![
        "-v".to_owned(),
        "info".to_owned(),
        "-nostdin".to_owned(),
        "-flags2".to_owned(),
        "fast".to_owned(),
        "-skip_frame".to_owned(),
        "nokey".to_owned(),
    ];
    if use_d3d11va {
        args.extend([
            "-hwaccel".to_owned(),
            "d3d11va".to_owned(),
            "-hwaccel_output_format".to_owned(),
            "d3d11".to_owned(),
        ]);
    } else {
        let threads = if low_priority { "2" } else { "4" };
        args.extend(["-threads".to_owned(), threads.to_owned()]);
    }
    if range_start > 0.0 {
        args.extend(["-ss".to_owned(), format!("{range_start:.6}")]);
    }
    args.extend([
        "-t".to_owned(),
        format!("{duration:.6}"),
        "-i".to_owned(),
        path.to_string_lossy().into_owned(),
        "-map".to_owned(),
        format!("0:{video_stream}"),
        "-an".to_owned(),
        "-sn".to_owned(),
        "-dn".to_owned(),
    ]);
    // Emit at most ~1 keyframe per second at 1280x720 grayscale so Windows OCR
    // gets sharp HUD text while decoding stays near ~1.5 s on 1440p60 clips.
    let filter = if use_d3d11va {
        format!(
            "hwdownload,format=nv12,select='isnan(prev_selected_t)+gte(t-prev_selected_t,{OCR_MIN_STEP_SECONDS})',scale={OCR_WIDTH}:{OCR_HEIGHT}:flags=fast_bilinear,format=gray,showinfo"
        )
    } else {
        format!(
            "select='isnan(prev_selected_t)+gte(t-prev_selected_t,{OCR_MIN_STEP_SECONDS})',scale={OCR_WIDTH}:{OCR_HEIGHT}:flags=fast_bilinear,format=gray,showinfo"
        )
    };
    args.extend([
        "-vf".to_owned(),
        filter,
        "-vsync".to_owned(),
        "0".to_owned(),
        "-f".to_owned(),
        "rawvideo".to_owned(),
        "-pix_fmt".to_owned(),
        "gray".to_owned(),
        "pipe:1".to_owned(),
    ]);

    let flags = CREATE_NO_WINDOW
        | if low_priority {
            BELOW_NORMAL_PRIORITY_CLASS
        } else {
            0
        };
    let mut child = Command::new(ffmpeg)
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(flags)
        .spawn()
        .map_err(|e| format!("Could not start FFmpeg OCR decoder: {e}"))?;

    let mut stdout = child.stdout.take().ok_or("Missing FFmpeg stdout pipe")?;
    let stderr = child.stderr.take().ok_or("Missing FFmpeg stderr pipe")?;

    let pts_thread = std::thread::spawn(move || {
        let mut pts = Vec::new();
        let reader = BufReader::new(stderr);
        for line in reader.lines().map_while(std::result::Result::ok) {
            if let Some(pos) = line.find("pts_time:") {
                let tail = &line[pos + 9..];
                let token = tail.split_whitespace().next().unwrap_or("");
                if let Ok(t) = token.parse::<f64>()
                    && t.is_finite()
                {
                    pts.push(t);
                }
            }
        }
        pts
    });

    // Bounded channel keeps memory capped while overlapping FFmpeg decode with
    // multi-threaded WinRT OCR.
    let (tx, rx) = mpsc::sync_channel::<(usize, Vec<u8>)>(OCR_WORKERS * 2);
    let rx = Arc::new(Mutex::new(rx));
    let cancel_workers = Arc::clone(cancel);
    let results = Arc::new(Mutex::new(Vec::<(usize, FrameOcrMatch)>::new()));

    let mut workers = Vec::with_capacity(OCR_WORKERS);
    for _ in 0..OCR_WORKERS {
        let rx_cloned = Arc::clone(&rx);
        let res_cloned = Arc::clone(&results);
        let cancel_cloned = Arc::clone(&cancel_workers);
        workers.push(std::thread::spawn(move || {
            let Some(session) = platform_windows::OcrSession::new() else {
                return;
            };
            loop {
                if cancel_cloned.load(std::sync::atomic::Ordering::Acquire) {
                    break;
                }
                let job = {
                    let Ok(guard) = rx_cloned.lock() else {
                        break;
                    };
                    guard.recv().ok()
                };
                let Some((idx, frame)) = job else {
                    break;
                };
                if let Ok(lines) = session.recognize_gray8_lines(&frame, OCR_WIDTH, OCR_HEIGHT) {
                    let parsed = classify_ocr_lines(0.0, &lines);
                    if let Ok(mut out) = res_cloned.lock() {
                        out.push((idx, parsed));
                    }
                }
            }
        }));
    }

    let mut frame_index = 0_usize;
    let mut read_err: Option<String> = None;
    loop {
        if cancel.load(std::sync::atomic::Ordering::Acquire) {
            let _ = child.kill();
            let _ = child.wait();
            drop(tx);
            for w in workers {
                let _ = w.join();
            }
            let _ = pts_thread.join();
            return Err("Operation cancelled".into());
        }
        let mut buf = vec![0_u8; OCR_FRAME_BYTES];
        match read_exact_or_eof(&mut stdout, &mut buf) {
            Ok(true) => {
                if tx.send((frame_index, buf)).is_err() {
                    break;
                }
                frame_index += 1;
            }
            Ok(false) => break,
            Err(err) => {
                read_err = Some(err.to_string());
                break;
            }
        }
    }
    drop(tx);
    for w in workers {
        let _ = w.join();
    }
    let pts = pts_thread.join().unwrap_or_default();
    let status = child
        .wait()
        .map_err(|e| format!("Failed waiting for FFmpeg OCR decoder: {e}"))?;
    check_cancel(cancel)?;
    if let Some(err) = read_err {
        return Err(format!("Failed reading OCR frames: {err}").into());
    }
    if !status.success() || frame_index == 0 {
        return Err("OCR frame extraction produced no frames".into());
    }

    let mut indexed = Arc::try_unwrap(results)
        .ok()
        .and_then(|m| m.into_inner().ok())
        .unwrap_or_default();
    indexed.sort_by_key(|(idx, _)| *idx);

    let first_pts = pts.first().copied().unwrap_or(0.0);
    let mut out = Vec::with_capacity(indexed.len());
    for (idx, mut m) in indexed {
        let t = pts
            .get(idx)
            .map(|&p| (p - first_pts).max(0.0))
            .unwrap_or_else(|| {
                if frame_index <= 1 {
                    0.0
                } else {
                    (idx as f64 / (frame_index - 1) as f64) * duration
                }
            });
        m.time_sec = t;
        out.push(m);
    }
    Ok(out)
}

fn read_exact_or_eof<R: Read>(reader: &mut R, buf: &mut [u8]) -> std::io::Result<bool> {
    let mut filled = 0;
    while filled < buf.len() {
        let n = reader.read(&mut buf[filled..])?;
        if n == 0 {
            return Ok(false);
        }
        filled += n;
    }
    Ok(true)
}

/// Normalize OCR lines and extract negative overlay flags (full frame) and
/// positive gameplay-event tags (central play zone only, filtering out outer
/// corner global kill feeds and minimap/chat chatter).
fn classify_ocr_lines(time_sec: f64, lines: &[platform_windows::OcrTextLine]) -> FrameOcrMatch {
    let mut full_collapsed = String::new();
    let mut center_collapsed = String::new();

    for line in lines {
        let norm: String = line
            .text
            .to_ascii_uppercase()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if norm.is_empty() {
            continue;
        }
        if !full_collapsed.is_empty() {
            full_collapsed.push(' ');
        }
        full_collapsed.push_str(&norm);

        // Positive play popups (eliminations, knocks, shield breaks, goals,
        // boss kills, victory banners) appear across the center and right-mid
        // play area rather than the left-edge global kill-feed/quest tracker
        // (`cx < 0.20`) or top-right minimap/status corner (`cx > 0.82, cy < 0.15`).
        let in_left_feed = line.norm_cx < 0.20;
        let in_top_right_corner = line.norm_cx > 0.82 && line.norm_cy < 0.15;
        if !in_left_feed && !in_top_right_corner && (0.08..=0.92).contains(&line.norm_cy) {
            if !center_collapsed.is_empty() {
                center_collapsed.push(' ');
            }
            center_collapsed.push_str(&norm);
        }
    }

    // Strip "<enemy> is now spectating you" notices before checking negative
    // spectator overlays so eliminating an enemy who then spectates you is
    // never misclassified as you being dead/spectating.
    let neg_haystack = full_collapsed.replace("SPECTATING YOU", " ");
    let mut negative_tag = None;
    for &phrase in NEGATIVE_OVERLAY_PHRASES {
        if neg_haystack.contains(phrase) {
            negative_tag = Some(phrase);
            break;
        }
    }

    // Strip victim/death phrases and passive item labels before checking
    // positive play words so dying or picking up a passive item never scores.
    let mut positive_haystack = center_collapsed;
    for strip_phrase in [
        "ELIMINATED BY",
        "KILLED BY",
        "KNOCKED BY",
        "DOWNED BY",
        "YOU DIED",
        "YOU PLACED",
        "VICTORY CROWN",
    ] {
        positive_haystack = positive_haystack.replace(strip_phrase, " ");
    }

    let mut strong_tags = Vec::new();
    let mut medium_tags = Vec::new();

    if negative_tag.is_none() {
        for &phrase in POSITIVE_STRONG_PHRASES {
            if positive_haystack.contains(phrase) {
                strong_tags.push(phrase);
            }
        }
        for &phrase in POSITIVE_MEDIUM_PHRASES {
            if positive_haystack.contains(phrase) {
                medium_tags.push(phrase);
            }
        }
        // Whole-word matching for short combat tokens.
        let mut score_tokens = Vec::new();
        for token in positive_haystack.split(|c: char| !c.is_ascii_alphanumeric() && c != '+') {
            if token.is_empty() {
                continue;
            }
            for &word in POSITIVE_STRONG_WORDS {
                if token == word && !strong_tags.contains(&word) {
                    strong_tags.push(word);
                }
            }
            for &word in POSITIVE_MEDIUM_WORDS {
                if token == word && !medium_tags.contains(&word) {
                    medium_tags.push(word);
                }
            }
            for &score in POSITIVE_SCORE_TOKENS {
                if token == score && !score_tokens.contains(&score) {
                    score_tokens.push(score);
                }
            }
        }
        // Bare XP/score numbers (`+400`, `+800`) can fire on mundane looting or
        // passive quests; only count them when paired with a real combat/play tag.
        if !strong_tags.is_empty() || !medium_tags.is_empty() {
            medium_tags.extend(score_tokens);
        }
    }

    FrameOcrMatch {
        time_sec,
        negative_tag,
        strong_tags,
        medium_tags,
    }
}

#[cfg(test)]
fn classify_ocr_text(time_sec: f64, raw_text: &str) -> FrameOcrMatch {
    classify_ocr_lines(
        time_sec,
        &[platform_windows::OcrTextLine {
            text: raw_text.to_owned(),
            norm_cx: 0.5,
            norm_cy: 0.5,
            norm_h: 0.04,
        }],
    )
}

/// Convert sparse frame OCR matches into 10 Hz highlight curves with temporal
/// novelty filtering (rejecting permanent static HUD labels).
fn build_ocr_timeline(frames: &[FrameOcrMatch], total_bins: usize) -> OcrTimeline {
    let frames_scanned = frames.len();
    let mut event_signal = vec![0.0_f32; total_bins];
    let mut negative_overlay = vec![false; total_bins];

    if frames_scanned == 0 || total_bins == 0 {
        return OcrTimeline {
            event_signal,
            negative_overlay,
        };
    }

    // Count how often each positive tag appears across the clip. Any tag
    // visible on > 25% of frames (and >= 4 frames) is treated as a static HUD
    // label rather than a transient play popup.
    let mut tag_counts: HashMap<&'static str, usize> = HashMap::new();
    for f in frames {
        for &t in &f.strong_tags {
            *tag_counts.entry(t).or_insert(0) += 1;
        }
        for &t in &f.medium_tags {
            *tag_counts.entry(t).or_insert(0) += 1;
        }
    }
    let max_transient_frames = ((frames_scanned as f64) * 0.25).ceil().max(3.0) as usize;
    let is_transient = |tag: &&'static str| -> bool {
        tag_counts
            .get(tag)
            .copied()
            .is_some_and(|c| c <= max_transient_frames)
    };

    // Estimate step spacing so negative overlays smoothly span consecutive
    // overlay frames without leaving gaps between 1-second samples.
    let step_bins = if frames_scanned >= 2 {
        let dt = (frames.last().unwrap().time_sec - frames.first().unwrap().time_sec)
            / (frames_scanned - 1) as f64;
        ((dt / BIN_SECONDS).ceil() as usize).clamp(8, 35)
    } else {
        15
    };

    for (idx, f) in frames.iter().enumerate() {
        let center = ((f.time_sec / BIN_SECONDS).round() as usize).min(total_bins - 1);
        if f.negative_tag.is_some() {
            let lo = center.saturating_sub(step_bins / 2);
            let hi = (center + step_bins / 2 + 1).min(total_bins);
            for slot in &mut negative_overlay[lo..hi] {
                *slot = true;
            }
            // Bridge directly to the next frame if it is also a negative overlay.
            if let Some(next) = frames.get(idx + 1)
                && next.negative_tag.is_some()
            {
                let next_bin = ((next.time_sec / BIN_SECONDS).round() as usize).min(total_bins);
                for slot in &mut negative_overlay[center..next_bin] {
                    *slot = true;
                }
            }
            continue;
        }

        let transient_strong: Vec<&'static str> =
            f.strong_tags.iter().copied().filter(is_transient).collect();
        let transient_medium: Vec<&'static str> =
            f.medium_tags.iter().copied().filter(is_transient).collect();

        if transient_strong.is_empty() && transient_medium.is_empty() {
            continue;
        }

        // Strong play popup (ELIMINATED / KNOCKED / HEADSHOT / VICTORY / GOAL)
        // or multiple simultaneous medium popups (+1000 + SHIELD CRACKED).
        let strength = if !transient_strong.is_empty() {
            (1.15
                + 0.25 * (transient_strong.len().saturating_sub(1) as f32)
                + 0.20 * (transient_medium.len() as f32))
                .min(1.85)
        } else {
            (0.60 + 0.22 * (transient_medium.len().saturating_sub(1) as f32)).min(1.25)
        };

        // An elimination/score popup appears *just after* the actual shot/play:
        // project an asymmetric kernel spanning 4.0 s before the popup and 1.5 s
        // after so the action leading into the kill is cleanly reinforced.
        let lead_bins = 40_usize;
        let trail_bins = 15_usize;
        let lo = center.saturating_sub(lead_bins);
        let hi = (center + trail_bins + 1).min(total_bins);
        for (bin, slot) in event_signal[lo..hi].iter_mut().enumerate() {
            let b = lo + bin;
            let weight = if b <= center {
                let d = (center - b) as f32 / lead_bins as f32;
                1.0 - 0.55 * d
            } else {
                let d = (b - center) as f32 / trail_bins as f32;
                1.0 - 0.70 * d
            };
            *slot = slot.max(strength * weight);
        }
    }

    OcrTimeline {
        event_signal,
        negative_overlay,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ocr_classifier_distinguishes_eliminations_from_death_screens_and_substrings() {
        let elim = classify_ocr_text(10.0, "ELIMINATED enemy123 +1000 XP SHIELD CRACKED");
        assert!(elim.negative_tag.is_none());
        assert!(elim.strong_tags.contains(&"ELIMINATED"));
        assert!(elim.medium_tags.contains(&"SHIELD CRACKED"));
        assert!(elim.medium_tags.contains(&"+1000"));

        let death = classify_ocr_text(50.0, "YOU PLACED #15 ELIMINATED BY AEVZY7 SPECTATING");
        assert!(death.negative_tag.is_some());
        assert!(death.strong_tags.is_empty());
        assert!(death.medium_tags.is_empty());

        let false_sub = classify_ocr_text(20.0, "UPGRADE SKILL TREE IN PLACE");
        assert!(false_sub.negative_tag.is_none());
        assert!(false_sub.strong_tags.is_empty());
        assert!(false_sub.medium_tags.is_empty());

        // Outer-corner global kill feed must not trigger positive play tags,
        // while outer-corner SPECTATING overlay still marks negative.
        let corner_feed = classify_ocr_lines(
            15.0,
            &[platform_windows::OcrTextLine {
                text: "RandomPlayer KNOCKED OtherPlayer".to_owned(),
                norm_cx: 0.10,
                norm_cy: 0.78,
                norm_h: 0.02,
            }],
        );
        assert!(corner_feed.strong_tags.is_empty());
        let corner_spec = classify_ocr_lines(
            80.0,
            &[platform_windows::OcrTextLine {
                text: "SPECTATING: AEVZY7".to_owned(),
                norm_cx: 0.90,
                norm_cy: 0.02,
                norm_h: 0.02,
            }],
        );
        assert_eq!(corner_spec.negative_tag, Some("SPECTATING"));

        // Post-round buy phase / combat report with "KILL +800" must be masked as negative.
        let buy_phase = classify_ocr_text(148.0, "BUY PHASE COMBAT REPORT KILL +800");
        assert_eq!(buy_phase.negative_tag, Some("BUY PHASE"));
        assert!(buy_phase.strong_tags.is_empty());
        assert!(buy_phase.medium_tags.is_empty());
    }

    #[test]
    fn ocr_timeline_filters_permanent_static_hud_labels_and_keeps_transient_popups() {
        let mut frames = Vec::new();
        for sec in 0..60 {
            let text = if sec == 30 {
                "CRITICAL +1000 ELIMINATED"
            } else {
                // Static HUD word visible every second must be ignored.
                "CRITICAL"
            };
            frames.push(classify_ocr_text(sec as f64, text));
        }
        let tl = build_ocr_timeline(&frames, 600);
        // At calm t=10 s, static "CRITICAL" should produce zero signal.
        assert_eq!(tl.event_signal[100], 0.0);
        // Around t=27..30 s (lead-in + popup), transient "ELIMINATED" + "+1000" should fire.
        assert!(tl.event_signal[285] > 0.8);
        assert!(tl.event_signal[300] > 1.2);
    }
}
