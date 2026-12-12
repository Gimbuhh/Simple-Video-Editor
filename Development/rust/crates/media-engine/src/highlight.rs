//! Local multi-modal highlight analysis for Simple Video Editor v1.2.
//!
//! Uses the bundled FFmpeg tools and pure safe Rust signal processing:
//! - Audio: 16 kHz mono PCM -> 10 Hz loudness, spectral flux, spectral flatness,
//!   speech-band VAD with hangover smoothing, and vocal excitement.
//!   When a recording has two audio streams (common in Shadowplay game+mic
//!   captures), both streams contribute to speech-boundary protection and vocal
//!   reaction cues.
//! - Video: full-clip RGB24 (160x90) analysis using a fast keyframe D3D11VA
//!   pass (`-skip_frame nokey` when keyframes are dense, e.g. Shadowplay/OBS)
//!   with automatic fallback to uniform 2/4 fps D3D11VA or CPU decode. Measures
//!   pan-compensated localized contrast, bright luma flashes, vivid color/chroma
//!   bursts (hitmarkers, shields, banners), HUD-zone popups, and center-reticle
//!   focus without mixing incompatible frame intervals.
//! - Scoring: sustained multi-modal event arcs with delayed vocal-reaction
//!   coupling, gentle Instant Replay recency prior on long replays, dialogue-safe
//!   boundary snapping, and a strict abstention gate.

use super::*;
use serde::{Deserialize, Serialize};
use std::f32::consts::PI;
use std::time::Instant;

const BIN_SECONDS: f64 = 0.1;
const AUDIO_SAMPLE_RATE: usize = 16_000;
const SAMPLES_PER_BIN: usize = 1_600; // 0.1 s at 16 kHz
const FFT_SIZE: usize = 512;
const VIDEO_WIDTH: usize = 160;
const VIDEO_HEIGHT: usize = 90;
const VIDEO_CHANNELS: usize = 3; // RGB24
const VIDEO_FRAME_BYTES: usize = VIDEO_WIDTH * VIDEO_HEIGHT * VIDEO_CHANNELS;
const GRID_COLS: usize = 8;
const GRID_ROWS: usize = 5;
const MAX_ANALYZED_SECONDS: f64 = 4.0 * 3600.0;
const MIN_ANALYZED_SECONDS: f64 = 15.0;
const MIN_AUDIBLE_TRACK_P95_DB: f32 = -34.0;
const MIN_AUDIBLE_ARC_PEAK_DB: f32 = -28.0;
const HIGHLIGHT_CACHE_VERSION: &str = "sve-highlight-1.2.0-2";
const MAX_SUGGESTIONS: usize = 4;
const ACTIVITY_CURVE_SAMPLES: usize = 160;
const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HighlightOptions {
    pub range_start: f64,
    pub range_end: Option<f64>,
    pub audio_stream: usize,
    pub low_priority: bool,
    /// Hint that the recording was just saved via Instant Replay / Quick Clip,
    /// strengthening the late-replay recency prior on clips >= 60 s.
    pub instant_replay: bool,
}

impl Default for HighlightOptions {
    fn default() -> Self {
        Self {
            range_start: 0.0,
            range_end: None,
            audio_stream: 0,
            low_priority: false,
            instant_replay: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HighlightSuggestion {
    pub start: f64,
    pub end: f64,
    pub core_start: f64,
    pub core_end: f64,
    pub score: f64,
    pub prominence: f64,
    pub audio_evidence: f64,
    pub video_evidence: f64,
    pub vocal_evidence: f64,
    pub start_speech_level: f64,
    pub end_speech_level: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HighlightReport {
    pub suggestion: Option<HighlightSuggestion>,
    /// Distinct, non-overlapping highlight suggestions sorted chronologically
    /// (up to `MAX_SUGGESTIONS`). When non-empty, `suggestion` holds the
    /// highest-ranked entry from this list.
    #[serde(default)]
    pub suggestions: Vec<HighlightSuggestion>,
    /// Downsampled 0..=255 multi-modal activity curve across `[analyzed_start, analyzed_end]`
    /// for rendering a visual excitement sparkline on the timeline.
    #[serde(default)]
    pub activity_curve: Vec<u8>,
    pub reason: String,
    pub analyzed_start: f64,
    pub analyzed_end: f64,
    pub audio_streams_analyzed: usize,
    pub audio_extract_ms: u64,
    pub video_extract_ms: u64,
    pub scoring_ms: u64,
    pub candidates_considered: usize,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct AudioBin {
    pub rms_db: f32,
    pub crest: f32,
    pub speech_ratio: f32,
    pub presence_db: f32,
    pub low_db: f32,
    pub flux: f32,
    pub flatness: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct VideoBin {
    pub global_diff: f32,
    /// Pan-compensated localized spatial contrast + flash transients.
    pub local_action: f32,
    /// Sudden upper-decile luminance burst (muzzle flash, explosion, banner).
    pub luma_flash: f32,
    /// Vivid chroma/color onset burst (hitmarkers, shield breaks, kill banners, abilities).
    pub color_flash: f32,
    /// Excess localized change/vivid popup in common edge & banner HUD zones.
    pub hud_burst: f32,
    /// Center-viewport localized action relative to outer-ring camera motion.
    pub center_focus: f32,
    /// True when both top and bottom strips are solid near-black letterbox bars
    /// (e.g. spectator/death/summary overlays in otherwise full-frame games).
    pub letterboxed: bool,
    pub scene_cut: bool,
    pub static_frame: bool,
}

struct ExtractJob<'a> {
    ffmpeg: &'a Path,
    path: &'a Path,
    stream_index: u32,
    range_start: f64,
    duration: f64,
    low_priority: bool,
}

impl Tools {
    /// Analyze a recording (or trimmed section) and return either one strong,
    /// boundary-refined highlight suggestion or an honest abstention.
    pub fn suggest_highlight(
        &self,
        source: &MediaSource,
        options: HighlightOptions,
        cancel: &Cancel,
    ) -> Result<HighlightReport> {
        check_cancel(cancel)?;
        let authorized = media_path::RecordingPath::authorize(Path::new(&source.path))?;
        let analyzed_start = options.range_start.clamp(0.0, source.duration);
        let analyzed_end = options
            .range_end
            .unwrap_or(source.duration)
            .clamp(analyzed_start, source.duration);
        let span = analyzed_end - analyzed_start;
        if !span.is_finite() || span < MIN_ANALYZED_SECONDS {
            return Ok(HighlightReport {
                suggestion: None,
                suggestions: Vec::new(),
                activity_curve: Vec::new(),
                reason: "Section is too short for a highlight suggestion".into(),
                analyzed_start,
                analyzed_end,
                audio_streams_analyzed: 0,
                audio_extract_ms: 0,
                video_extract_ms: 0,
                scoring_ms: 0,
                candidates_considered: 0,
            });
        }
        if span > MAX_ANALYZED_SECONDS {
            return Err("Recording section exceeds the maximum highlight analysis length".into());
        }

        // Fast disk cache lookup keyed by source identity + analyzed range +
        // selected stream + mode + analyzer version.
        let cache_file = self.highlight_cache_path(
            source,
            analyzed_start,
            analyzed_end,
            options.audio_stream,
            options.instant_replay,
        );
        if let Ok(path) = &cache_file
            && path.is_file()
            && let Ok(bytes) = std::fs::read(path)
            && bytes.len() <= 1024 * 1024
            && let Ok(mut cached) = serde_json::from_slice::<HighlightReport>(&bytes)
        {
            cached.audio_extract_ms = 0;
            cached.video_extract_ms = 0;
            cached.scoring_ms = 0;
            return Ok(cached);
        }

        // 1. Extract full-range 10 Hz audio features (~220 ms in release) and
        //    retain 16 kHz mono PCM on the primary track for local YAMNet ML.
        //    Run audio before video so two FFmpeg processes do not contend for
        //    disk I/O on the same multi-gigabyte MP4 (and so quiet recordings
        //    exit early without touching video decode).
        let audio_timer = Instant::now();
        let mut primary_pcm: Vec<f32> = Vec::new();
        let audio_tracks = if source.audio.is_empty() {
            Vec::new()
        } else {
            let primary_idx = options.audio_stream.min(source.audio.len() - 1);
            let primary_job = ExtractJob {
                ffmpeg: &self.ffmpeg,
                path: authorized.as_path(),
                stream_index: source.audio[primary_idx].index,
                range_start: analyzed_start,
                duration: span,
                low_priority: options.low_priority,
            };
            // Retain PCM for clips up to 20 minutes (<= 76 MB RAM).
            let keep_pcm = span <= 1200.0;
            if source.audio.len() >= 2 {
                let secondary_idx = if primary_idx == 0 { 1 } else { 0 };
                let secondary_job = ExtractJob {
                    ffmpeg: &self.ffmpeg,
                    path: authorized.as_path(),
                    stream_index: source.audio[secondary_idx].index,
                    range_start: analyzed_start,
                    duration: span,
                    low_priority: options.low_priority,
                };
                let (primary_res, secondary_res) = std::thread::scope(|s| {
                    let h1 = s.spawn(move || extract_audio_bins(&primary_job, keep_pcm, cancel));
                    let h2 = s.spawn(move || extract_audio_bins(&secondary_job, false, cancel));
                    (
                        h1.join()
                            .unwrap_or_else(|_| Err("Audio worker panicked".into())),
                        h2.join()
                            .unwrap_or_else(|_| Err("Audio worker panicked".into())),
                    )
                });
                let (p_bins, p_pcm) = primary_res?;
                primary_pcm = p_pcm;
                let mut tracks = vec![p_bins];
                if let Ok((secondary, _)) = secondary_res {
                    tracks.push(secondary);
                }
                tracks
            } else {
                let (p_bins, p_pcm) = extract_audio_bins(&primary_job, keep_pcm, cancel)?;
                primary_pcm = p_pcm;
                vec![p_bins]
            }
        };
        let audio_extract_ms = audio_timer.elapsed().as_millis() as u64;
        check_cancel(cancel)?;

        // Fast early exit when audio tracks exist but contain only near-silence /
        // ambient noise hum (e.g. quiet UI screen recordings).
        if !audio_tracks.is_empty() && !any_track_audible(&audio_tracks) {
            let report = HighlightReport {
                suggestion: None,
                suggestions: Vec::new(),
                activity_curve: Vec::new(),
                reason: "Audio level is too quiet for a clear highlight".into(),
                analyzed_start,
                analyzed_end,
                audio_streams_analyzed: audio_tracks.len(),
                audio_extract_ms,
                video_extract_ms: 0,
                scoring_ms: 0,
                candidates_considered: 0,
            };
            if let Ok(path) = &cache_file {
                write_highlight_cache(path, &report);
            }
            return Ok(report);
        }

        // 2. Full-clip RGB24 video extraction.
        //    For clips >= 20 s, try a fast keyframe-only D3D11VA pass first: on
        //    Shadowplay/OBS recordings (0.5-2 s GOP) this decodes the entire
        //    3-minute 1440p60 clip in ~1.5 s with zero blind spots. For sparse-GOP
        //    or static recordings, fall back automatically to uniform decode.
        let video_timer = Instant::now();
        let sample_fps = if source.width >= 1920 || source.height >= 1080 || span > 60.0 {
            2.0
        } else {
            4.0
        };
        let prefer_hw = source.width >= 1280 || source.height >= 720;
        let total_bins = ((span / BIN_SECONDS).round() as usize)
            .max(audio_tracks.iter().map(Vec::len).max().unwrap_or(0));

        let full_job = ExtractJob {
            ffmpeg: &self.ffmpeg,
            path: authorized.as_path(),
            stream_index: source.video_stream,
            range_start: analyzed_start,
            duration: span,
            low_priority: options.low_priority,
        };
        // Run Layer 2 YAMNet CPU inference concurrently with FFmpeg video
        // decode (zero disk I/O contention, ~140 ms hidden behind video decode).
        let yamnet_ffmpeg = self.ffmpeg.clone();
        let yamnet_low = options.low_priority;
        let yamnet_handle = if !primary_pcm.is_empty() {
            Some(std::thread::spawn(move || {
                crate::yamnet::classify_audio_yamnet(
                    &yamnet_ffmpeg,
                    &primary_pcm,
                    total_bins,
                    yamnet_low,
                )
            }))
        } else {
            None
        };

        let nokey_fps = if span > 600.0 { 1.0 } else { 2.0 };
        let nokey_bins = if span >= 20.0 {
            extract_video_full_nokey(&full_job, nokey_fps, prefer_hw, total_bins, cancel)?
        } else {
            None
        };

        let (video_bins, decoded_mask) = if let Some(bins) = nokey_bins {
            (bins, None)
        } else if !audio_tracks.is_empty() && span > 60.0 {
            let windows = select_audio_video_windows(&audio_tracks, span, total_bins);
            if windows.is_empty() {
                let report = HighlightReport {
                    suggestion: None,
                    suggestions: Vec::new(),
                    activity_curve: Vec::new(),
                    reason: "No moment stood out strongly above the rest of the section".into(),
                    analyzed_start,
                    analyzed_end,
                    audio_streams_analyzed: audio_tracks.len(),
                    audio_extract_ms,
                    video_extract_ms: 0,
                    scoring_ms: 0,
                    candidates_considered: 0,
                };
                if let Ok(path) = &cache_file {
                    write_highlight_cache(path, &report);
                }
                return Ok(report);
            }
            if windows.len() == 1 && windows[0].0 <= 0.05 && windows[0].1 >= span - 0.05 {
                (
                    extract_video_window(&full_job, sample_fps, prefer_hw, cancel)?,
                    None,
                )
            } else {
                let mut combined_bins = vec![VideoBin::default(); total_bins];
                let mut mask = vec![false; total_bins];
                for (w_start, w_end) in windows {
                    check_cancel(cancel)?;
                    let w_dur = (w_end - w_start).max(1.0);
                    let job = ExtractJob {
                        ffmpeg: &self.ffmpeg,
                        path: authorized.as_path(),
                        stream_index: source.video_stream,
                        range_start: analyzed_start + w_start,
                        duration: w_dur,
                        low_priority: options.low_priority,
                    };
                    let bins = extract_video_window(&job, sample_fps, prefer_hw, cancel)?;
                    let offset = (w_start / BIN_SECONDS).round() as usize;
                    for (j, bin) in bins.into_iter().enumerate() {
                        let idx = offset + j;
                        if idx < total_bins {
                            combined_bins[idx] = bin;
                            mask[idx] = true;
                        }
                    }
                }
                (combined_bins, Some(mask))
            }
        } else {
            (
                extract_video_window(&full_job, sample_fps, prefer_hw, cancel)?,
                None,
            )
        };
        // Layer 1: Native Windows OCR over sampled keyframes (~1 FPS, 1280x720
        // gray) on real-resolution non-static recordings up to 10 minutes.
        let mostly_static = {
            let static_bins = video_bins.iter().filter(|b| b.static_frame).count();
            video_bins.is_empty() || (static_bins as f64 / video_bins.len() as f64) > 0.90
        };
        let ocr_timeline =
            if !mostly_static && source.width >= 640 && source.height >= 360 && span <= 600.0 {
                crate::ocr_scan::scan_video_ocr(
                    &self.ffmpeg,
                    authorized.as_path(),
                    source.video_stream,
                    analyzed_start,
                    span,
                    total_bins,
                    options.low_priority,
                    cancel,
                )
                .ok()
                .flatten()
            } else {
                None
            };
        let yamnet_timeline = yamnet_handle
            .and_then(|h| h.join().ok())
            .and_then(|r| r.ok())
            .flatten();

        let video_extract_ms = video_timer.elapsed().as_millis() as u64;
        check_cancel(cancel)?;

        let scoring_timer = Instant::now();
        let mut report = analyze_features_full(
            &audio_tracks,
            &video_bins,
            decoded_mask.as_deref(),
            ocr_timeline.as_ref(),
            yamnet_timeline.as_ref(),
            analyzed_start,
            analyzed_end,
            source.rate,
            options.instant_replay,
        );
        report.audio_extract_ms = audio_extract_ms;
        report.video_extract_ms = video_extract_ms;
        report.scoring_ms = scoring_timer.elapsed().as_millis() as u64;
        if let Ok(path) = &cache_file {
            write_highlight_cache(path, &report);
        }
        Ok(report)
    }

    fn highlight_cache_path(
        &self,
        source: &MediaSource,
        analyzed_start: f64,
        analyzed_end: f64,
        audio_stream: usize,
        instant_replay: bool,
    ) -> Result<PathBuf> {
        let base = self.cache_key(source)?;
        let key = format!(
            "{:x}",
            Sha256::digest(
                format!(
                    "{HIGHLIGHT_CACHE_VERSION}|{base}|{:.3}|{:.3}|{audio_stream}|{}",
                    analyzed_start,
                    analyzed_end,
                    u8::from(instant_replay),
                )
                .as_bytes()
            )
        );
        Ok(self
            .cache_directory("highlights")?
            .join(format!("{key}.json")))
    }
}

fn write_highlight_cache(path: &Path, report: &HighlightReport) {
    let temporary = path.with_extension(format!("{}.tmp", project_store::unique_id()));
    if let Ok(bytes) = serde_json::to_vec(report)
        && std::fs::write(&temporary, bytes).is_ok()
    {
        let _ = platform_windows::replace_file(&temporary, path);
    }
    let _ = std::fs::remove_file(temporary);
}

fn any_track_audible(audio_tracks: &[Vec<AudioBin>]) -> bool {
    audio_tracks.iter().any(|track| {
        let rms: Vec<f32> = track.iter().map(|b| b.rms_db).collect();
        percentile(&rms, 0.95) >= MIN_AUDIBLE_TRACK_P95_DB
    })
}

/// For long clips (> 60 s), identify the strongest audio-active windows plus a
/// calm baseline probe so video decode skips long silent/idle stretches while
/// capping total decoded duration on busy gameplay replays.
fn select_audio_video_windows(
    audio_tracks: &[Vec<AudioBin>],
    span: f64,
    n: usize,
) -> Vec<(f64, f64)> {
    if n == 0 || span <= 60.0 {
        return vec![(0.0, span)];
    }
    let mut audio_z = vec![0.0_f32; n];
    let mut vocal_z = vec![0.0_f32; n];
    let mut max_rms_db = vec![-70.0_f32; n];
    for (track_idx, track) in audio_tracks.iter().enumerate() {
        let (t_audio_z, t_vocal_z, _) = derive_audio_curves(track, n);
        for i in 0..n {
            if let Some(b) = track.get(i) {
                max_rms_db[i] = max_rms_db[i].max(b.rms_db);
            }
            if track_idx == 0 {
                audio_z[i] = t_audio_z[i];
                vocal_z[i] = t_vocal_z[i];
            } else {
                audio_z[i] = audio_z[i].max(t_audio_z[i] * 0.85);
                vocal_z[i] = vocal_z[i].max(t_vocal_z[i]);
            }
        }
    }
    let mut asig = vec![0.0_f32; n];
    for i in 0..n {
        let vocal_near = vocal_z[i..(i + 26).min(n)]
            .iter()
            .enumerate()
            .fold(0.0_f32, |acc, (off, &v)| {
                acc.max(v * (1.0 - off as f32 / 32.0))
            });
        asig[i] = soft_cap(0.72 * audio_z[i] + 0.48 * vocal_near);
    }

    let collect_spans =
        |enter: f32, stay: f32, min_bins: usize, rms_margin: f32| -> Vec<(f64, f64)> {
            let mut spans = Vec::new();
            let mut i = 0;
            while i < n {
                if asig[i] >= enter && max_rms_db[i] >= MIN_AUDIBLE_ARC_PEAK_DB - rms_margin {
                    let start_i = i;
                    while i < n && asig[i] >= stay {
                        i += 1;
                    }
                    if i - start_i >= min_bins {
                        let s_sec = (start_i as f64 * BIN_SECONDS - 8.0).max(0.0);
                        let e_sec = (i as f64 * BIN_SECONDS + 8.0).min(span);
                        spans.push((s_sec, e_sec));
                    }
                } else {
                    i += 1;
                }
            }
            spans
        };

    let mut active_spans = collect_spans(0.50, 0.28, 10, 2.0);
    if active_spans.is_empty() {
        active_spans = collect_spans(0.40, 0.24, 6, 3.0);
    }
    if active_spans.is_empty() {
        return Vec::new();
    }

    // Score individual active spans before merging so one long noisy stretch
    // cannot absorb the entire video-decode budget and starve distinct fights
    // later in a multi-minute Instant Replay.
    let budget = (span * 0.58).clamp(65.0, 110.0);
    let mut scored: Vec<(f64, f64, f64)> = active_spans
        .into_iter()
        .map(|(s, e)| {
            // Bound any single unmerged window around its loudest core so one
            // continuous noisy stretch doesn't monopolize the decode budget.
            let (ws, we) = if e - s > 28.0 {
                let lo = ((s / BIN_SECONDS).floor() as usize).min(n);
                let hi = ((e / BIN_SECONDS).ceil() as usize).min(n).max(lo + 1);
                let mut best_i = lo;
                let mut best_v = -1.0_f32;
                for (offset, &v) in asig[lo..hi].iter().enumerate() {
                    if v > best_v {
                        best_v = v;
                        best_i = lo + offset;
                    }
                }
                let center = best_i as f64 * BIN_SECONDS;
                ((center - 14.0).max(s), (center + 14.0).min(e))
            } else {
                (s, e)
            };
            let lo = ((ws / BIN_SECONDS).floor() as usize).min(n);
            let hi = ((we / BIN_SECONDS).ceil() as usize).min(n).max(lo + 1);
            let slice = &asig[lo..hi];
            let peak = f64::from(slice.iter().copied().fold(0.0_f32, f32::max));
            let active_sum: f64 = slice
                .iter()
                .filter(|&&v| v >= 0.45)
                .map(|&v| f64::from(v))
                .sum();
            let energy = (active_sum * BIN_SECONDS).min(12.0);
            let strength = peak * 3.2 + energy * 0.35;
            (ws, we, strength)
        })
        .collect();
    scored.sort_by(|a, b| b.2.total_cmp(&a.2));

    let mut selected: Vec<(f64, f64)> = Vec::new();
    let mut used = 0.0_f64;

    // First pass: guarantee temporal coverage by reserving the strongest window
    // in each third of the recording (so late-replay highlights are never
    // starved by early-replay noise).
    for bucket in 0..3 {
        let b_lo = span * (bucket as f64 / 3.0);
        let b_hi = span * ((bucket + 1) as f64 / 3.0);
        if let Some(&(s, e, _)) = scored.iter().find(|&&(s, e, _)| {
            let mid = (s + e) * 0.5;
            mid >= b_lo && mid <= b_hi && !selected.iter().any(|&(ps, pe)| s < pe && e > ps)
        }) {
            let dur = (e - s).max(0.0);
            if selected.is_empty() || used + dur <= budget {
                selected.push((s, e));
                used += dur;
            }
        }
    }

    // Second pass: fill remaining decode budget with the strongest remaining windows.
    for (s, e, _) in scored {
        if selected.iter().any(|&(ps, pe)| s >= ps && e <= pe) {
            continue;
        }
        let added = {
            let mut extra = (e - s).max(0.0);
            for &(ps, pe) in &selected {
                let ov = (e.min(pe) - s.max(ps)).max(0.0);
                extra = (extra - ov).max(0.0);
            }
            extra
        };
        if added <= 0.5 {
            continue;
        }
        if selected.is_empty() || used + added <= budget {
            selected.push((s, e));
            used += added;
        }
    }
    selected.sort_by(|a, b| a.0.total_cmp(&b.0));

    // Merge overlapping or nearby selected windows (within 6 s).
    let mut merged: Vec<(f64, f64)> = Vec::new();
    for (s, e) in selected {
        if let Some(prev) = merged.last_mut()
            && s <= prev.1 + 6.0
        {
            prev.1 = prev.1.max(e);
            continue;
        }
        merged.push((s, e));
    }
    let mut selected = merged;

    let covered: f64 = selected.iter().map(|(s, e)| e - s).sum();
    if covered >= span * 0.65 {
        return vec![(0.0, span)];
    }

    // Include one 8 s calm baseline probe in the largest uncovered gap so
    // video contrast normalization sees genuine baseline motion even when the
    // selected window is dense action.
    if covered < span * 0.55 {
        let mut best_gap: Option<(f64, f64)> = None;
        let mut cursor = 0.0_f64;
        for &(s, e) in &selected {
            if s - cursor >= 10.0 {
                let cand = (cursor, s);
                if best_gap.is_none_or(|(bs, be)| cand.1 - cand.0 > be - bs) {
                    best_gap = Some(cand);
                }
            }
            cursor = cursor.max(e);
        }
        if span - cursor >= 10.0 {
            let cand = (cursor, span);
            if best_gap.is_none_or(|(bs, be)| cand.1 - cand.0 > be - bs) {
                best_gap = Some(cand);
            }
        }
        if let Some((gs, ge)) = best_gap {
            let mid = 0.5 * (gs + ge);
            let bs = (mid - 4.0).max(gs);
            let be = (bs + 8.0).min(ge);
            selected.push((bs, be));
            selected.sort_by(|a, b| a.0.total_cmp(&b.0));
        }
    }
    selected
}

fn spawn_flags(low_priority: bool) -> u32 {
    if low_priority {
        CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS
    } else {
        CREATE_NO_WINDOW
    }
}

fn extract_audio_bins(
    job: &ExtractJob<'_>,
    keep_pcm: bool,
    cancel: &Cancel,
) -> Result<(Vec<AudioBin>, Vec<f32>)> {
    use std::os::windows::process::CommandExt;
    check_cancel(cancel)?;
    let mut args = vec![
        "-v".to_owned(),
        "error".to_owned(),
        "-nostdin".to_owned(),
        "-threads".to_owned(),
        "2".to_owned(),
        "-filter_threads".to_owned(),
        "1".to_owned(),
    ];
    if job.range_start > 0.001 {
        args.push("-ss".to_owned());
        args.push(format!("{:.3}", job.range_start));
    }
    args.push("-i".to_owned());
    args.push(
        job.path
            .to_str()
            .ok_or("Invalid recording path")?
            .to_owned(),
    );
    args.push("-t".to_owned());
    args.push(format!("{:.3}", job.duration));
    args.extend([
        "-map".to_owned(),
        format!("0:{}", job.stream_index),
        "-vn".to_owned(),
        "-sn".to_owned(),
        "-dn".to_owned(),
        "-af".to_owned(),
        "aresample=16000:async=1:first_pts=0".to_owned(),
        "-ac".to_owned(),
        "1".to_owned(),
        "-ar".to_owned(),
        AUDIO_SAMPLE_RATE.to_string(),
        "-f".to_owned(),
        "f32le".to_owned(),
        "pipe:1".to_owned(),
    ]);

    let mut child = Command::new(job.ffmpeg)
        .creation_flags(spawn_flags(job.low_priority))
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;

    let mut stdout = child.stdout.take().unwrap();
    let flag = cancel.clone();
    let expected_bins = ((job.duration / BIN_SECONDS).ceil() as usize).saturating_add(16);
    let worker = std::thread::spawn(move || -> Result<(Vec<AudioBin>, Vec<f32>)> {
        let mut bins = Vec::with_capacity(expected_bins.min(150_000));
        let mut pcm = if keep_pcm {
            Vec::with_capacity((expected_bins * SAMPLES_PER_BIN).min(20_000_000))
        } else {
            Vec::new()
        };
        let mut raw = vec![0_u8; SAMPLES_PER_BIN * 4];
        let mut samples = vec![0.0_f32; SAMPLES_PER_BIN];
        let mut prev_mag = vec![0.0_f32; FFT_SIZE / 2];
        let mut has_prev = false;
        let hann = hann_window(FFT_SIZE);

        loop {
            check_cancel(&flag)?;
            let mut filled = 0;
            while filled < raw.len() {
                let n = stdout.read(&mut raw[filled..])?;
                if n == 0 {
                    break;
                }
                filled += n;
            }
            if filled < 4 {
                break;
            }
            let sample_count = filled / 4;
            samples.fill(0.0);
            for (dst, chunk) in samples
                .iter_mut()
                .zip(raw[..sample_count * 4].chunks_exact(4))
            {
                let v = f32::from_le_bytes(chunk.try_into().unwrap());
                *dst = if v.is_finite() { v } else { 0.0 };
            }
            if keep_pcm {
                pcm.extend_from_slice(&samples[..sample_count]);
            }
            let bin = compute_audio_bin(
                &samples[..sample_count],
                &hann,
                &mut prev_mag,
                &mut has_prev,
            );
            bins.push(bin);
            if bins.len() > 200_000 {
                return Err("Audio analysis exceeded length limit".into());
            }
            if filled < raw.len() {
                break;
            }
        }
        Ok((bins, pcm))
    });

    let status = wait_cancelable_child(&mut child, cancel)?;
    let result = worker
        .join()
        .map_err(|_| "Audio analysis worker failed")??;
    check_cancel(cancel)?;
    if !status.success() {
        return Err("Audio feature extraction failed".into());
    }
    Ok(result)
}

fn wait_cancelable_child(
    child: &mut std::process::Child,
    cancel: &Cancel,
) -> Result<std::process::ExitStatus> {
    loop {
        if cancel.load(Ordering::Acquire) {
            let _ = child.kill();
        }
        if child.try_wait()?.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    Ok(child.wait()?)
}

fn build_video_decode_args(
    job: &ExtractJob<'_>,
    sample_fps: f64,
    use_d3d11va: bool,
    nokey: bool,
) -> Result<Vec<String>> {
    let mut args = vec!["-v".to_owned(), "error".to_owned(), "-nostdin".to_owned()];
    if nokey {
        args.extend(["-skip_frame".to_owned(), "nokey".to_owned()]);
    }
    args.extend(["-flags2".to_owned(), "fast".to_owned()]);
    if use_d3d11va {
        args.extend([
            "-hwaccel".to_owned(),
            "d3d11va".to_owned(),
            "-hwaccel_output_format".to_owned(),
            "d3d11".to_owned(),
        ]);
    } else {
        let threads = if job.low_priority { "2" } else { "4" };
        args.extend([
            "-threads".to_owned(),
            threads.to_owned(),
            "-filter_threads".to_owned(),
            "1".to_owned(),
        ]);
    }
    if job.range_start > 0.001 {
        args.push("-ss".to_owned());
        args.push(format!("{:.3}", job.range_start));
    }
    args.push("-i".to_owned());
    args.push(
        job.path
            .to_str()
            .ok_or("Invalid recording path")?
            .to_owned(),
    );
    args.push("-t".to_owned());
    args.push(format!("{:.3}", job.duration));
    let filter = if use_d3d11va {
        format!(
            "fps={sample_fps},hwdownload,format=nv12|p010,scale={VIDEO_WIDTH}:{VIDEO_HEIGHT}:flags=fast_bilinear,format=rgb24"
        )
    } else {
        format!(
            "fps={sample_fps},scale={VIDEO_WIDTH}:{VIDEO_HEIGHT}:flags=fast_bilinear,format=rgb24"
        )
    };
    args.extend([
        "-map".to_owned(),
        format!("0:{}", job.stream_index),
        "-an".to_owned(),
        "-sn".to_owned(),
        "-dn".to_owned(),
        "-vf".to_owned(),
        filter,
        "-f".to_owned(),
        "rawvideo".to_owned(),
        "pipe:1".to_owned(),
    ]);
    Ok(args)
}

fn extract_video_full_nokey(
    job: &ExtractJob<'_>,
    sample_fps: f64,
    prefer_hw: bool,
    target_bins: usize,
    cancel: &Cancel,
) -> Result<Option<Vec<VideoBin>>> {
    if prefer_hw {
        match extract_video_full_nokey_inner(job, sample_fps, true, target_bins, cancel) {
            Ok(res) => return Ok(res),
            Err(err) => {
                if cancel.load(Ordering::Acquire) {
                    return Err(err);
                }
            }
        }
    }
    match extract_video_full_nokey_inner(job, sample_fps, false, target_bins, cancel) {
        Ok(res) => Ok(res),
        Err(err) if cancel.load(Ordering::Acquire) => Err(err),
        Err(_) => Ok(None),
    }
}

fn extract_video_full_nokey_inner(
    job: &ExtractJob<'_>,
    sample_fps: f64,
    use_d3d11va: bool,
    target_bins: usize,
    cancel: &Cancel,
) -> Result<Option<Vec<VideoBin>>> {
    use std::os::windows::process::CommandExt;
    check_cancel(cancel)?;
    let args = build_video_decode_args(job, sample_fps, use_d3d11va, true)?;
    let mut child = Command::new(job.ffmpeg)
        .creation_flags(spawn_flags(job.low_priority))
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;

    struct NokeySampled {
        timed_bins: Vec<(f64, VideoBin)>,
        max_gap: f64,
        last_unique_t: f64,
    }
    let mut stdout = child.stdout.take().unwrap();
    let flag = cancel.clone();
    let worker = std::thread::spawn(move || -> Result<NokeySampled> {
        let mut timed_bins: Vec<(f64, VideoBin)> = Vec::new();
        let mut frame = vec![0_u8; VIDEO_FRAME_BYTES];
        let mut prev_frame = vec![0_u8; VIDEO_FRAME_BYTES];
        let mut prev_hist = [0.0_f32; 16];
        let mut prev_bright = 0.0_f32;
        let mut has_prev = false;
        let mut slot_idx = 0_usize;
        let mut prev_unique_t = 0.0_f64;
        let mut max_gap = 0.0_f64;

        loop {
            check_cancel(&flag)?;
            let mut filled = 0;
            while filled < VIDEO_FRAME_BYTES {
                let n = stdout.read(&mut frame[filled..])?;
                if n == 0 {
                    break;
                }
                filled += n;
            }
            if filled < VIDEO_FRAME_BYTES {
                break;
            }
            let t = slot_idx as f64 / sample_fps;
            slot_idx += 1;

            if has_prev && frame == prev_frame {
                // Repeated keyframe emitted by the fps filter on sparse GOPs;
                // do not fabricate a fake zero-motion frame.
                continue;
            }
            let (hist, bright) = rgb_luma_stats(&frame);
            if has_prev {
                max_gap = max_gap.max(t - prev_unique_t);
                timed_bins.push((
                    t,
                    compute_video_bin_rgb(
                        &prev_frame,
                        &frame,
                        &prev_hist,
                        &hist,
                        prev_bright,
                        bright,
                    ),
                ));
            } else {
                timed_bins.push((t, VideoBin::default()));
                has_prev = true;
            }
            prev_unique_t = t;
            prev_frame.copy_from_slice(&frame);
            prev_hist = hist;
            prev_bright = bright;
            if timed_bins.len() > 100_000 {
                return Err("Video analysis exceeded length limit".into());
            }
        }
        Ok(NokeySampled {
            timed_bins,
            max_gap,
            last_unique_t: prev_unique_t,
        })
    });

    let status = wait_cancelable_child(&mut child, cancel)?;
    let sampled = worker
        .join()
        .map_err(|_| "Video analysis worker failed")??;
    check_cancel(cancel)?;
    if !status.success() {
        return Err("Keyframe video extraction failed".into());
    }
    let min_distinct = ((job.duration * 0.45).round() as usize).max(8);
    if sampled.timed_bins.len() < min_distinct
        || sampled.max_gap > 3.0
        || sampled.last_unique_t < job.duration - 4.0
    {
        return Ok(None);
    }
    Ok(Some(resample_timed_video_bins(
        &sampled.timed_bins,
        target_bins,
    )))
}

fn extract_video_window(
    job: &ExtractJob<'_>,
    sample_fps: f64,
    prefer_hw: bool,
    cancel: &Cancel,
) -> Result<Vec<VideoBin>> {
    if prefer_hw
        && let Ok(bins) = extract_video_window_inner(job, sample_fps, true, cancel)
        && !bins.is_empty()
    {
        return Ok(bins);
    }
    extract_video_window_inner(job, sample_fps, false, cancel)
}

fn extract_video_window_inner(
    job: &ExtractJob<'_>,
    sample_fps: f64,
    use_d3d11va: bool,
    cancel: &Cancel,
) -> Result<Vec<VideoBin>> {
    use std::os::windows::process::CommandExt;
    check_cancel(cancel)?;
    let args = build_video_decode_args(job, sample_fps, use_d3d11va, false)?;
    let mut child = Command::new(job.ffmpeg)
        .creation_flags(spawn_flags(job.low_priority))
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;

    let mut stdout = child.stdout.take().unwrap();
    let flag = cancel.clone();
    let worker = std::thread::spawn(move || -> Result<Vec<VideoBin>> {
        let mut raw_bins = Vec::new();
        let mut frame = vec![0_u8; VIDEO_FRAME_BYTES];
        let mut prev_frame = vec![0_u8; VIDEO_FRAME_BYTES];
        let mut prev_hist = [0.0_f32; 16];
        let mut prev_bright = 0.0_f32;
        let mut has_prev = false;

        loop {
            check_cancel(&flag)?;
            let mut filled = 0;
            while filled < VIDEO_FRAME_BYTES {
                let n = stdout.read(&mut frame[filled..])?;
                if n == 0 {
                    break;
                }
                filled += n;
            }
            if filled < VIDEO_FRAME_BYTES {
                break;
            }
            let (hist, bright) = rgb_luma_stats(&frame);
            if has_prev {
                raw_bins.push(compute_video_bin_rgb(
                    &prev_frame,
                    &frame,
                    &prev_hist,
                    &hist,
                    prev_bright,
                    bright,
                ));
            } else {
                raw_bins.push(VideoBin::default());
                has_prev = true;
            }
            prev_frame.copy_from_slice(&frame);
            prev_hist = hist;
            prev_bright = bright;
            if raw_bins.len() > 100_000 {
                return Err("Video analysis exceeded length limit".into());
            }
        }
        Ok(raw_bins)
    });

    let status = wait_cancelable_child(&mut child, cancel)?;
    let sampled = worker
        .join()
        .map_err(|_| "Video analysis worker failed")??;
    check_cancel(cancel)?;
    if !status.success() {
        return Err("Video feature extraction failed".into());
    }
    let target_bins = ((job.duration / BIN_SECONDS).round() as usize).max(1);
    Ok(resample_video_bins(&sampled, sample_fps, target_bins))
}

fn lerp_video_bin(a: VideoBin, b: VideoBin, alpha: f32) -> VideoBin {
    let inv = 1.0 - alpha;
    VideoBin {
        global_diff: a.global_diff * inv + b.global_diff * alpha,
        local_action: a.local_action * inv + b.local_action * alpha,
        luma_flash: a.luma_flash * inv + b.luma_flash * alpha,
        color_flash: a.color_flash * inv + b.color_flash * alpha,
        hud_burst: a.hud_burst * inv + b.hud_burst * alpha,
        center_focus: a.center_focus * inv + b.center_focus * alpha,
        letterboxed: (alpha < 0.5 && a.letterboxed) || (alpha >= 0.5 && b.letterboxed),
        scene_cut: (alpha < 0.5 && a.scene_cut) || (alpha >= 0.5 && b.scene_cut),
        static_frame: a.static_frame && b.static_frame,
    }
}

fn resample_video_bins(sampled: &[VideoBin], sample_fps: f64, target_bins: usize) -> Vec<VideoBin> {
    if sampled.is_empty() {
        return vec![VideoBin::default(); target_bins];
    }
    let mut out = Vec::with_capacity(target_bins);
    for i in 0..target_bins {
        let t = (i as f64 + 0.5) * BIN_SECONDS;
        let pos = (t * sample_fps).clamp(0.0, (sampled.len() - 1) as f64);
        let lo = pos.floor() as usize;
        let hi = (lo + 1).min(sampled.len() - 1);
        let alpha = (pos - lo as f64) as f32;
        out.push(lerp_video_bin(sampled[lo], sampled[hi], alpha));
    }
    out
}

fn resample_timed_video_bins(timed: &[(f64, VideoBin)], target_bins: usize) -> Vec<VideoBin> {
    if timed.is_empty() {
        return vec![VideoBin::default(); target_bins];
    }
    let mut out = Vec::with_capacity(target_bins);
    let mut cursor = 0_usize;
    for i in 0..target_bins {
        let t = (i as f64 + 0.5) * BIN_SECONDS;
        while cursor + 1 < timed.len() && timed[cursor + 1].0 <= t {
            cursor += 1;
        }
        let (t0, b0) = timed[cursor];
        if cursor + 1 >= timed.len() || t <= t0 {
            out.push(b0);
        } else {
            let (t1, b1) = timed[cursor + 1];
            let dt = (t1 - t0).max(1e-6);
            let alpha = ((t - t0) / dt).clamp(0.0, 1.0) as f32;
            out.push(lerp_video_bin(b0, b1, alpha));
        }
    }
    out
}

#[inline]
fn rgb_luma(r: u8, g: u8, b: u8) -> u8 {
    ((77 * u32::from(r) + 150 * u32::from(g) + 29 * u32::from(b)) >> 8) as u8
}

#[inline]
fn is_hud_block(bx: usize, by: usize) -> bool {
    // Common game-agnostic HUD zones across shooters/action games:
    // - top-right kill feed/status: (6..=7, 0..=1)
    // - bottom-left kill feed/chat: (0..=1, 3..=4)
    // - upper-center medal/banner: (3..=4, 0)
    // - lower-center elim/XP popup: (2..=5, 3), (3..=4, 4)
    (bx >= 6 && by <= 1)
        || (bx <= 1 && by >= 3)
        || ((3..=4).contains(&bx) && by == 0)
        || ((2..=5).contains(&bx) && by == 3)
        || ((3..=4).contains(&bx) && by == 4)
}

#[inline]
fn is_center_block(bx: usize, by: usize) -> bool {
    (2..=5).contains(&bx) && (1..=3).contains(&by)
}

#[inline]
fn is_outer_block(bx: usize, by: usize) -> bool {
    bx == 0 || bx == GRID_COLS - 1 || by == 0 || by == GRID_ROWS - 1
}

fn rgb_luma_stats(frame: &[u8]) -> ([f32; 16], f32) {
    let mut counts = [0_u32; 16];
    let mut bright_pixels = 0_u32;
    let pixel_count = (frame.len() / VIDEO_CHANNELS).max(1);
    for px in frame.chunks_exact(VIDEO_CHANNELS) {
        let y = rgb_luma(px[0], px[1], px[2]);
        counts[(y >> 4) as usize] += 1;
        if y >= 205 {
            bright_pixels += 1;
        }
    }
    let inv = 1.0 / (pixel_count as f32);
    let mut hist = [0.0_f32; 16];
    for (dst, count) in hist.iter_mut().zip(counts) {
        *dst = count as f32 * inv;
    }
    (hist, bright_pixels as f32 * inv)
}

fn compute_video_bin_rgb(
    prev: &[u8],
    curr: &[u8],
    prev_hist: &[f32; 16],
    curr_hist: &[f32; 16],
    prev_bright: f32,
    curr_bright: f32,
) -> VideoBin {
    let block_w = VIDEO_WIDTH / GRID_COLS;
    let block_h = VIDEO_HEIGHT / GRID_ROWS;
    let block_pixels = (block_w * block_h) as f32 * 255.0;
    let mut block_sums = [0_u32; GRID_COLS * GRID_ROWS];
    let mut total_sum = 0_u64;
    let mut vivid_spike_pixels = 0_u32;
    let mut hud_crisp_pixels = 0_u32;
    let mut hud_total_pixels = 0_u32;
    let mut top_bar_dark = 0_u32;
    let mut top_bar_luma_sum = 0_u32;
    let mut bot_bar_dark = 0_u32;
    let mut bot_bar_luma_sum = 0_u32;

    for y in 0..VIDEO_HEIGHT {
        let by = (y / block_h).min(GRID_ROWS - 1);
        let row_offset = y * VIDEO_WIDTH;
        for x in 0..VIDEO_WIDTH {
            let bx = (x / block_w).min(GRID_COLS - 1);
            let p_idx = (row_offset + x) * VIDEO_CHANNELS;
            let pr = prev[p_idx];
            let pg = prev[p_idx + 1];
            let pb = prev[p_idx + 2];
            let cr = curr[p_idx];
            let cg = curr[p_idx + 1];
            let cb = curr[p_idx + 2];

            let py = rgb_luma(pr, pg, pb);
            let cy = rgb_luma(cr, cg, cb);
            if y < 2 {
                top_bar_luma_sum += u32::from(cy);
                if cy < 30 {
                    top_bar_dark += 1;
                }
            } else if y >= VIDEO_HEIGHT - 3 {
                bot_bar_luma_sum += u32::from(cy);
                if cy < 30 {
                    bot_bar_dark += 1;
                }
            }
            let luma_diff = cy.abs_diff(py) as u32;
            let rgb_diff =
                (cr.abs_diff(pr) as u32 + cg.abs_diff(pg) as u32 + cb.abs_diff(pb) as u32) / 3;
            let diff = luma_diff.max(rgb_diff);
            total_sum += u64::from(diff);
            block_sums[by * GRID_COLS + bx] += diff;

            let p_sat = pr.max(pg).max(pb) - pr.min(pg).min(pb);
            let c_sat = cr.max(cg).max(cb) - cr.min(cg).min(cb);
            // Require luminous vivid spikes (hitmarkers, shield breaks, muzzle/ability
            // flashes, kill banners) so panning from gray rocks onto green grass or sky
            // does not trigger false chroma bursts.
            if c_sat >= 85 && cy >= 130 && c_sat > p_sat.saturating_add(45) {
                vivid_spike_pixels += 1;
            }
            if is_hud_block(bx, by) {
                hud_total_pixels += 1;
                if diff >= 40 && ((c_sat >= 80 && cy >= 120) || cy >= 210) {
                    hud_crisp_pixels += 1;
                }
            }
        }
    }

    let top_bar_pixels = (2 * VIDEO_WIDTH) as u32;
    let bot_bar_pixels = (3 * VIDEO_WIDTH) as u32;
    let letterboxed = top_bar_luma_sum < top_bar_pixels * 26
        && bot_bar_luma_sum < bot_bar_pixels * 26
        && top_bar_dark * 100 >= top_bar_pixels * 82
        && bot_bar_dark * 100 >= bot_bar_pixels * 82;

    let pixel_count = (VIDEO_WIDTH * VIDEO_HEIGHT) as f32;
    let global_diff = (total_sum as f32) / (pixel_count * 255.0);
    let mut raw_blocks = [0.0_f32; GRID_COLS * GRID_ROWS];
    for (dst, sum) in raw_blocks.iter_mut().zip(block_sums) {
        *dst = sum as f32 / block_pixels;
    }

    // When top/bottom letterbox bars are present, exclude rows 0 and 4 from
    // median/top statistics so static black bars cannot artificially deflate
    // the background median and inflate localized contrast.
    let mut active_blocks = [0.0_f32; GRID_COLS * GRID_ROWS];
    let mut active_len = 0_usize;
    for by in 0..GRID_ROWS {
        if letterboxed && (by == 0 || by == GRID_ROWS - 1) {
            continue;
        }
        for bx in 0..GRID_COLS {
            active_blocks[active_len] = raw_blocks[by * GRID_COLS + bx];
            active_len += 1;
        }
    }
    let sorted_blocks = &mut active_blocks[..active_len.max(1)];
    sorted_blocks.sort_by(|a, b| a.total_cmp(b));
    let median_block = sorted_blocks[sorted_blocks.len() / 2];
    let top_count = (sorted_blocks.len() / 5).max(1);
    let top_mean = sorted_blocks[sorted_blocks.len() - top_count..]
        .iter()
        .sum::<f32>()
        / top_count as f32;

    // Outer-ring median & HUD/center diagnostics (stack-allocated, zero heap churn).
    let mut outer_vals = [0.0_f32; 22];
    let mut outer_len = 0_usize;
    let mut center_vals = [0.0_f32; 12];
    let mut center_len = 0_usize;
    let mut hud_excess = [0.0_f32; 16];
    let mut hud_len = 0_usize;
    for by in 0..GRID_ROWS {
        for bx in 0..GRID_COLS {
            let val = raw_blocks[by * GRID_COLS + bx];
            if is_outer_block(bx, by) && outer_len < outer_vals.len() {
                outer_vals[outer_len] = val;
                outer_len += 1;
            }
            if is_center_block(bx, by) && center_len < center_vals.len() {
                center_vals[center_len] = val;
                center_len += 1;
            }
            if is_hud_block(bx, by) && hud_len < hud_excess.len() {
                hud_excess[hud_len] = (val - 1.10 * median_block).max(0.0);
                hud_len += 1;
            }
        }
    }
    let outer_slice = &mut outer_vals[..outer_len];
    outer_slice.sort_by(|a, b| a.total_cmp(b));
    let outer_median = outer_slice
        .get(outer_slice.len() / 2)
        .copied()
        .unwrap_or(median_block);

    let center_slice = &mut center_vals[..center_len];
    center_slice.sort_by(|a, b| b.total_cmp(a));
    let center_top =
        center_slice.iter().take(3).sum::<f32>() / (center_slice.len().clamp(1, 3) as f32);
    let center_focus = (center_top - 1.05 * outer_median).max(0.0);

    let hud_slice = &mut hud_excess[..hud_len];
    hud_slice.sort_by(|a, b| b.total_cmp(a));
    let hud_top = hud_slice.iter().take(2).sum::<f32>() / (hud_slice.len().clamp(1, 2) as f32);
    let hud_vivid_ratio = hud_crisp_pixels as f32 / (hud_total_pixels.max(1) as f32);
    let hud_burst = hud_top + 0.35 * hud_vivid_ratio;

    let luma_flash = (curr_bright - prev_bright).max(0.0);
    let raw_color_flash = vivid_spike_pixels as f32 / pixel_count;
    // A localized flash affects a subset of the frame; if > 22% of the entire
    // frame simultaneously jumps in saturation, it is usually a scenery/camera
    // transition (e.g. exiting indoors onto sunlit grass/sky).
    let color_flash = if raw_color_flash > 0.22 {
        raw_color_flash * (0.22 / raw_color_flash).powi(2)
    } else {
        raw_color_flash
    };
    let local_spike = (top_mean - 0.72 * median_block).max(0.0);
    // Preserve high-speed 3D combat motion alongside localized contrast,
    // luminous muzzle/hit/ability flashes, and HUD kill/damage popups without
    // letting stationary peeking outscore full close-quarters fights.
    let local_action = local_spike
        + 0.35 * global_diff
        + 0.65 * luma_flash
        + 0.55 * color_flash
        + 0.30 * hud_burst;

    let hist_diff: f32 = prev_hist
        .iter()
        .zip(curr_hist.iter())
        .map(|(a, b)| (a - b).abs())
        .sum();
    let scene_cut = hist_diff > 0.48 && global_diff > 0.14;
    let static_frame = global_diff < 0.008 && top_mean < 0.025;

    VideoBin {
        global_diff,
        local_action,
        luma_flash,
        color_flash,
        hud_burst,
        center_focus,
        letterboxed,
        scene_cut,
        static_frame,
    }
}

fn hann_window(size: usize) -> Vec<f32> {
    (0..size)
        .map(|i| 0.5 * (1.0 - (2.0 * PI * i as f32 / (size - 1) as f32).cos()))
        .collect()
}

/// Pure-Rust in-place radix-2 Cooley-Tukey FFT (`size` must be a power of two).
fn fft_radix2(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0_usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let half = len / 2;
        let angle = -2.0 * PI / (len as f32);
        let wlen_re = angle.cos();
        let wlen_im = angle.sin();
        let mut i = 0;
        while i < n {
            let mut w_re = 1.0_f32;
            let mut w_im = 0.0_f32;
            for k in 0..half {
                let u_re = re[i + k];
                let u_im = im[i + k];
                let v_re = re[i + k + half] * w_re - im[i + k + half] * w_im;
                let v_im = re[i + k + half] * w_im + im[i + k + half] * w_re;
                re[i + k] = u_re + v_re;
                im[i + k] = u_im + v_im;
                re[i + k + half] = u_re - v_re;
                im[i + k + half] = u_im - v_im;
                let next_re = w_re * wlen_re - w_im * wlen_im;
                w_im = w_re * wlen_im + w_im * wlen_re;
                w_re = next_re;
            }
            i += len;
        }
        len <<= 1;
    }
}

fn compute_audio_bin(
    samples: &[f32],
    hann: &[f32],
    prev_mag: &mut [f32],
    has_prev: &mut bool,
) -> AudioBin {
    if samples.is_empty() {
        return AudioBin {
            rms_db: -70.0,
            ..Default::default()
        };
    }
    let mut sum_sq = 0.0_f64;
    let mut peak = 0.0_f32;
    for &s in samples {
        let a = s.abs();
        if a > peak {
            peak = a;
        }
        sum_sq += f64::from(s) * f64::from(s);
    }
    let rms = (sum_sq / samples.len() as f64).sqrt() as f32;
    let rms_db = (20.0 * (rms + 1e-6).log10()).clamp(-70.0, 0.0);
    let crest = peak / (rms + 1e-6);

    let mut avg_mag = [0.0_f32; FFT_SIZE / 2];
    let mut re = [0.0_f32; FFT_SIZE];
    let mut im = [0.0_f32; FFT_SIZE];
    let offsets = [
        0,
        samples.len().saturating_sub(FFT_SIZE) / 2,
        samples.len().saturating_sub(FFT_SIZE),
    ];
    let mut window_count = 0_usize;
    let mut last_offset = usize::MAX;
    for &offset in &offsets {
        if offset == last_offset {
            continue;
        }
        last_offset = offset;
        re.fill(0.0);
        im.fill(0.0);
        let end = (offset + FFT_SIZE).min(samples.len());
        for (i, &s) in samples[offset..end].iter().enumerate() {
            re[i] = s * hann[i];
        }
        fft_radix2(&mut re, &mut im);
        for k in 0..(FFT_SIZE / 2) {
            avg_mag[k] += (re[k] * re[k] + im[k] * im[k]).sqrt() / (FFT_SIZE as f32);
        }
        window_count += 1;
    }
    let inv_windows = 1.0 / (window_count.max(1) as f32);
    for m in &mut avg_mag {
        *m *= inv_windows;
    }

    let mut total_power = 1e-12_f32;
    let mut low_power = 0.0_f32;
    let mut speech_power = 0.0_f32;
    let mut presence_power = 0.0_f32;
    let mut flux = 0.0_f32;
    let mut log_sum = 0.0_f64;
    let mut arith_sum = 0.0_f64;
    let flat_start = 4_usize; // ~125 Hz
    let flat_end = 224_usize; // ~7000 Hz

    for k in 1..(FFT_SIZE / 2) {
        let mag = avg_mag[k];
        let power = mag * mag;
        total_power += power;
        if (2..=8).contains(&k) {
            low_power += power; // 62 - 250 Hz
        }
        if (10..=102).contains(&k) {
            speech_power += power; // 312 - 3187 Hz
        }
        if (80..=208).contains(&k) {
            presence_power += power; // 2500 - 6500 Hz
        }
        if *has_prev {
            let delta = mag - prev_mag[k];
            if delta > 0.0 {
                flux += delta;
            }
        }
        if (flat_start..flat_end).contains(&k) {
            let m = f64::from(mag.max(1e-7));
            log_sum += m.ln();
            arith_sum += m;
        }
    }
    prev_mag.copy_from_slice(&avg_mag);
    *has_prev = true;

    let flat_bins = (flat_end - flat_start) as f64;
    let geo = (log_sum / flat_bins).exp();
    let arith = (arith_sum / flat_bins).max(1e-7);
    let flatness = (geo / arith).clamp(0.0, 1.0) as f32;

    let speech_ratio = (speech_power / total_power).clamp(0.0, 1.0);
    let presence_db = (10.0 * (presence_power + 1e-12).log10()).clamp(-70.0, 0.0);
    let low_db = (10.0 * (low_power + 1e-12).log10()).clamp(-70.0, 0.0);

    AudioBin {
        rms_db,
        crest,
        speech_ratio,
        presence_db,
        low_db,
        flux,
        flatness,
    }
}

#[derive(Clone, Debug)]
struct CandidateArc {
    core_start: usize,
    core_end: usize,
    raw_score: f64,
    score: f64,
    prominence: f64,
    sustained_prom: f64,
    peak_prominence: f64,
    peak: f64,
    audio_evidence: f64,
    video_evidence: f64,
    vocal_evidence: f64,
    ocr_peak: f64,
    yamnet_peak: f64,
    live_video_ratio: f64,
    arc_peak_rms_db: f32,
}

/// Core pure-Rust analyzer. Deterministic and testable on synthetic feature
/// timelines without invoking FFmpeg.
#[cfg(test)]
pub(crate) fn analyze_features(
    audio_tracks: &[Vec<AudioBin>],
    video_bins: &[VideoBin],
    analyzed_start: f64,
    analyzed_end: f64,
    rate: FrameRate,
) -> HighlightReport {
    analyze_features_full(
        audio_tracks,
        video_bins,
        None,
        None,
        None,
        analyzed_start,
        analyzed_end,
        rate,
        false,
    )
}

#[cfg(test)]
fn analyze_features_masked(
    audio_tracks: &[Vec<AudioBin>],
    video_bins: &[VideoBin],
    decoded_mask: Option<&[bool]>,
    analyzed_start: f64,
    analyzed_end: f64,
    rate: FrameRate,
    instant_replay: bool,
) -> HighlightReport {
    analyze_features_full(
        audio_tracks,
        video_bins,
        decoded_mask,
        None,
        None,
        analyzed_start,
        analyzed_end,
        rate,
        instant_replay,
    )
}

#[allow(clippy::too_many_arguments)]
fn analyze_features_full(
    audio_tracks: &[Vec<AudioBin>],
    video_bins: &[VideoBin],
    decoded_mask: Option<&[bool]>,
    ocr: Option<&crate::ocr_scan::OcrTimeline>,
    yamnet: Option<&crate::yamnet::YamnetTimeline>,
    analyzed_start: f64,
    analyzed_end: f64,
    rate: FrameRate,
    instant_replay: bool,
) -> HighlightReport {
    let total_duration = (analyzed_end - analyzed_start).max(0.0);
    let n = ((total_duration / BIN_SECONDS).round() as usize)
        .max(video_bins.len())
        .max(audio_tracks.iter().map(Vec::len).max().unwrap_or(0));

    let abstain = |reason: &str, candidates_considered: usize| HighlightReport {
        suggestion: None,
        suggestions: Vec::new(),
        activity_curve: Vec::new(),
        reason: reason.to_owned(),
        analyzed_start,
        analyzed_end,
        audio_streams_analyzed: audio_tracks.len(),
        audio_extract_ms: 0,
        video_extract_ms: 0,
        scoring_ms: 0,
        candidates_considered,
    };

    if n < 150 || total_duration < MIN_ANALYZED_SECONDS {
        return abstain("Section is too short for a highlight suggestion", 0);
    }

    // 1. Video activity curve (suppressing 1-frame bare scene cuts so cuts alone
    //    cannot impersonate sustained visual action). Track transient letterbox
    //    bars (spectator/death/summary overlays in otherwise full-frame games).
    let mut video_raw = vec![0.0_f32; n];
    let mut global_diff = vec![0.0_f32; n];
    let mut letterboxed = vec![false; n];
    let mut scene_cut = vec![false; n];
    let mut static_frame = vec![true; n];
    for i in 0..n {
        if let Some(v) = video_bins.get(i) {
            video_raw[i] = v.local_action;
            global_diff[i] = v.global_diff;
            letterboxed[i] = v.letterboxed;
            scene_cut[i] = v.scene_cut;
            static_frame[i] = v.static_frame;
        }
    }
    let mut video_clean = video_raw.clone();
    for i in 0..n {
        if scene_cut[i] {
            let left = video_raw[i.saturating_sub(3)..i]
                .iter()
                .copied()
                .fold(0.0_f32, f32::min);
            let right = video_raw[(i + 1).min(n)..(i + 4).min(n)]
                .iter()
                .copied()
                .fold(0.0_f32, f32::min);
            video_clean[i] = left.max(right);
        }
    }
    let (decoded_count, static_count, fullframe_count) = match decoded_mask {
        Some(mask) => {
            let mut dec = 0usize;
            let mut st = 0usize;
            let mut ff = 0usize;
            for i in 0..n {
                if *mask.get(i).unwrap_or(&false) {
                    dec += 1;
                    if static_frame[i] {
                        st += 1;
                    }
                    if !letterboxed[i] {
                        ff += 1;
                    }
                }
            }
            (dec.max(1), st, ff)
        }
        None => (
            n,
            static_frame.iter().filter(|&&s| s).count(),
            letterboxed.iter().filter(|&&l| !l).count(),
        ),
    };
    let static_ratio = static_count as f64 / decoded_count as f64;
    if static_ratio > 0.94 {
        return abstain("Recording is almost entirely static", 0);
    }
    // Only treat letterboxed frames as spectator/death/cutscene overlays when
    // the recording also contains genuine full-frame gameplay (preserving
    // full-length 21:9 letterboxed recordings completely unchanged).
    let discount_transient_letterbox =
        fullframe_count >= 15 && (fullframe_count as f64 / decoded_count as f64) >= 0.12;

    // Combine transient letterbox bars AND OCR-detected non-gameplay overlays
    // (SPECTATING, YOU PLACED, ELIMINATED BY, FINDING NEXT MATCH, BUY PHASE, etc.)
    // into one overlay mask used for baseline exclusion, scoring, and boundaries.
    // A frame with a confirmed positive OCR play/victory banner (e.g. Valorant's
    // darkened "WON / ENEMY TEAM ELIMINATED" vignette) is never a negative letterbox.
    let overlay_frame: Vec<bool> = (0..n)
        .map(|i| {
            let ocr_pos =
                ocr.is_some_and(|o| o.event_signal.get(i).copied().unwrap_or(0.0) >= 0.50);
            let lb = discount_transient_letterbox && letterboxed[i] && !ocr_pos;
            let ocr_neg = ocr.is_some_and(|o| o.negative_overlay.get(i).copied().unwrap_or(false));
            lb || ocr_neg
        })
        .collect();
    let non_overlay_count = overlay_frame.iter().filter(|&&o| !o).count();
    let has_overlay_mask = non_overlay_count >= 15 && overlay_frame.iter().any(|&o| o);

    let video_smooth = smooth_triangular(&video_clean, 7); // ~1.5 s window
    let video_baseline_mask: Option<Vec<bool>> = if has_overlay_mask {
        Some(
            (0..n)
                .map(|i| {
                    let dec = decoded_mask.is_none_or(|m| *m.get(i).unwrap_or(&false));
                    dec && !overlay_frame[i]
                })
                .collect(),
        )
    } else {
        None
    };
    let video_z = match (video_baseline_mask.as_deref(), decoded_mask) {
        (Some(mask), _) => robust_positive_z_masked(&video_smooth, mask, 0.008),
        (None, Some(mask)) => robust_positive_z_masked(&video_smooth, mask, 0.008),
        (None, None) => robust_positive_z(&video_smooth, 0.008),
    };

    // 2. Audio curves + speech-boundary VAD across available tracks.
    let has_audio = !audio_tracks.is_empty();
    if has_audio && !any_track_audible(audio_tracks) {
        return abstain("Audio level is too quiet for a clear highlight", 0);
    }

    let mut audio_z = vec![0.0_f32; n];
    let mut vocal_z = vec![0.0_f32; n];
    let mut vad = vec![0.0_f32; n];
    let mut max_rms_db = vec![-70.0_f32; n];
    let mut primary_rms_db = vec![-70.0_f32; n];
    let primary_audible = audio_tracks.first().is_some_and(|track| {
        let rms: Vec<f32> = track.iter().map(|b| b.rms_db).collect();
        percentile(&rms, 0.95) >= MIN_AUDIBLE_TRACK_P95_DB
    });

    for (track_idx, track) in audio_tracks.iter().enumerate() {
        let (t_audio_z, t_vocal_z, t_vad) = derive_audio_curves(track, n);
        for i in 0..n {
            if let Some(b) = track.get(i) {
                max_rms_db[i] = max_rms_db[i].max(b.rms_db);
                if track_idx == 0 {
                    primary_rms_db[i] = b.rms_db;
                }
            }
            if track_idx == 0 {
                audio_z[i] = t_audio_z[i];
                vocal_z[i] = t_vocal_z[i];
            } else if primary_audible {
                // Separate microphone track in 2-track recordings (e.g. Shadowplay
                // game + mic): treat mic energy primarily as vocal reaction so
                // casual callouts over silent game audio cannot impersonate combat.
                audio_z[i] = audio_z[i].max(t_audio_z[i] * 0.25);
                vocal_z[i] = vocal_z[i].max(t_vocal_z[i].max(t_audio_z[i] * 0.55));
            } else {
                audio_z[i] = audio_z[i].max(t_audio_z[i] * 0.85);
                vocal_z[i] = vocal_z[i].max(t_vocal_z[i]);
            }
            vad[i] = vad[i].max(t_vad[i]);
        }
    }

    // 3. Delayed vocal-reaction coupling: a reaction within 4.0 s *after* an
    //    action peak reinforces the actual play leading into the reaction.
    let mut vocal_near = vec![0.0_f32; n];
    if has_audio {
        for i in 0..n {
            let end = (i + 41).min(n);
            let mut best = 0.0_f32;
            for (offset, &v) in vocal_z[i..end].iter().enumerate() {
                let decay = 1.0 - (offset as f32 / 50.0);
                best = best.max(v * decay);
            }
            vocal_near[i] = best;
        }
    }

    // 3b. Layer 2 YAMNet semantic audio curves (combat/impact, human reaction
    //     with 4.0 s delayed lookahead, and mundane ambient damping).
    //     Gate YAMNet probabilities by the primary track's own relative loudness
    //     (since YAMNet classifies track 0) so a loud separate microphone track
    //     cannot raise p95 and crush real in-game gunfire on track 0.
    let yamnet_rms_db = if primary_audible {
        &primary_rms_db
    } else {
        &max_rms_db
    };
    let clip_rms_p95 = percentile(yamnet_rms_db, 0.95);
    let mut ml_combat = vec![0.0_f32; n];
    let mut ml_reaction_near = vec![0.0_f32; n];
    let mut ml_mundane = vec![0.0_f32; n];
    if let Some(ym) = yamnet {
        let mut ml_reaction_gated = vec![0.0_f32; n];
        for i in 0..n {
            let loud_gate = ((yamnet_rms_db[i] - (clip_rms_p95 - 10.0)) / 7.0).clamp(0.0, 1.0);
            ml_combat[i] = ym.combat_prob.get(i).copied().unwrap_or(0.0) * loud_gate;
            ml_reaction_gated[i] = ym.reaction_prob.get(i).copied().unwrap_or(0.0) * loud_gate;
            ml_mundane[i] = ym.mundane_prob.get(i).copied().unwrap_or(0.0);
        }
        for i in 0..n {
            let end = (i + 41).min(n);
            let mut best = 0.0_f32;
            for (offset, &r) in ml_reaction_gated[i..end].iter().enumerate() {
                let decay = 1.0 - (offset as f32 / 50.0);
                best = best.max(r * decay);
            }
            ml_reaction_near[i] = best;
        }
    }
    let ml_combat_z = if yamnet.is_some() {
        robust_positive_z(&smooth_triangular(&ml_combat, 5), 0.08)
    } else {
        vec![0.0_f32; n]
    };

    // 3c. Layer 1 native Windows OCR transient gameplay-event impulse.
    let mut ocr_event = vec![0.0_f32; n];
    if let Some(o) = ocr {
        for (dst, &src) in ocr_event.iter_mut().zip(&o.event_signal) {
            *dst = src;
        }
    }

    // 4. Multi-modal combined event score.
    //    Suppress bins on static/frozen frames so loud audio over a menu or
    //    static desktop cannot score. On live non-static gameplay, fuse DSP
    //    audio + YAMNet semantic audio + RGB24 visual motion + transient OCR
    //    play cues while discounting death/spectator/menu overlays.
    let mut combined = vec![0.0_f32; n];
    let mut audio_signal = vec![0.0_f32; n];
    let live_video = smooth_triangular(
        &global_diff
            .iter()
            .zip(&static_frame)
            .enumerate()
            .map(|(idx, (&g, &s))| {
                let decoded = decoded_mask.is_none_or(|m| *m.get(idx).unwrap_or(&false));
                if !decoded || s {
                    0.0
                } else {
                    (g / 0.025).clamp(0.0, 1.0)
                }
            })
            .collect::<Vec<_>>(),
        5,
    );

    for i in 0..n {
        let vz = soft_cap(video_z[i]);
        let ov_weight = if overlay_frame[i] { 0.10_f32 } else { 1.0_f32 };
        let ocr_boost = 0.65 * ocr_event[i] * live_video[i];
        if has_audio {
            let base_az = if yamnet.is_some()
                && ml_mundane[i] > 0.45
                && ml_combat[i] < 0.12
                && ml_reaction_near[i] < 0.12
            {
                audio_z[i] * 0.55
            } else {
                audio_z[i]
            };
            let asig = if yamnet.is_some() {
                let ml_boost = 0.52 * ml_combat[i]
                    + 0.18 * soft_cap(ml_combat_z[i])
                    + 0.55 * ml_reaction_near[i];
                soft_cap(0.70 * base_az + 0.46 * vocal_near[i] + ml_boost)
            } else {
                soft_cap(0.75 * base_az + 0.50 * vocal_near[i])
            };
            audio_signal[i] = asig;
            if live_video[i] < 0.20 {
                // Static/menu frame: loud audio alone gets zero score.
                combined[i] = 0.0;
            } else {
                let synergy = (asig * vz).sqrt();
                let audio_led = asig * live_video[i] * (0.58 + 0.42 * (vz / (vz + 0.65)));
                let video_led = vz.min(asig * 0.85);
                // In tactical FPS games (e.g. Valorant/CS2), holding an angle
                // during a gunfight has low camera pan (`vz` near 0) despite
                // live video and high-confidence YAMNet gunfire/impact. Scale
                // by the low-pan gap so steady-crosshair fights register cleanly
                // without double-counting high-pan action.
                let ml_live_boost = if yamnet.is_some() {
                    let low_pan_gap = (1.0 - vz / 0.55).clamp(0.0, 1.0);
                    0.55 * ml_combat[i] * live_video[i] * low_pan_gap
                } else {
                    0.0
                };
                combined[i] = ((0.40 * synergy + 0.52 * audio_led + 0.08 * video_led)
                    + ocr_boost
                    + ml_live_boost)
                    * ov_weight;
            }
        } else {
            combined[i] = (vz + ocr_boost) * ov_weight;
        }
    }

    // 5. Hysteresis event-arc extraction + nearby-arc merging.
    let p65 = percentile(&combined, 0.65);
    let enter = (p65 + 0.55).max(if has_audio { 0.72 } else { 1.10 });
    let stay = (p65 + 0.22).max(if has_audio { 0.34 } else { 0.55 });

    let mut raw_spans: Vec<(usize, usize)> = Vec::new();
    let mut i = 0;
    while i < n {
        if combined[i] >= enter {
            let mut start = i;
            while start > 0 && combined[start - 1] >= stay {
                start -= 1;
            }
            let mut end = i + 1;
            while end < n && combined[end] >= stay {
                end += 1;
            }
            raw_spans.push((start, end));
            i = end;
        } else {
            i += 1;
        }
    }

    // Merge adjacent arcs separated by <= 5.5 s (or <= 6.5 s if speech bridges
    // the gap) unless separated by a dead static screen, overlay transition, or
    // a genuine quiet scene cut (bright mid-fight flashes/explosions should not
    // split one engagement into two fragments).
    let mut spans: Vec<(usize, usize)> = Vec::new();
    for (start, end) in raw_spans {
        if let Some(prev) = spans.last_mut() {
            let gap = start.saturating_sub(prev.1);
            let gap_static =
                gap > 0 && static_frame[prev.1..start].iter().filter(|&&s| s).count() * 2 >= gap;
            let gap_overlay = gap > 0 && overlay_frame[prev.1..start].iter().any(|&o| o);
            let gap_has_cut = scene_cut[prev.1..start].iter().any(|&c| c);
            let gap_active_combat =
                gap > 0 && (prev.1..start).any(|j| ml_combat[j] >= 0.25 || audio_signal[j] >= 0.65);
            let gap_cut = gap_has_cut && !gap_active_combat;
            let speech_bridged =
                gap > 0 && vad[prev.1..start].iter().filter(|&&v| v > 0.25).count() * 3 >= gap;
            let max_gap = if speech_bridged { 30 } else { 22 };
            if gap <= max_gap && !gap_static && !gap_overlay && !gap_cut {
                prev.1 = prev.1.max(end);
                continue;
            }
        }
        spans.push((start, end));
    }

    // 6. Score each candidate arc against the rest of the recording.
    let mut candidates = Vec::new();
    for (core_start, core_end) in spans {
        let core_len = core_end.saturating_sub(core_start);
        if core_len < 15 {
            continue;
        }
        let mut outside = Vec::with_capacity(n);
        let pad_lo = core_start.saturating_sub(30);
        let pad_hi = (core_end + 30).min(n);
        outside.extend_from_slice(&combined[..pad_lo]);
        outside.extend_from_slice(&combined[pad_hi..]);
        if outside.len() < 15 {
            continue;
        }
        let outside_baseline = f64::from(percentile(&outside, 0.72));
        let slice = &combined[core_start..core_end];
        let peak = f64::from(slice.iter().copied().fold(0.0_f32, f32::max));
        let mean_arc = f64::from(slice.iter().sum::<f32>()) / core_len as f64;
        let prominence = mean_arc - outside_baseline;
        let peak_prominence = peak - outside_baseline;

        // Best 4.0 s sustained prominence window inside the arc (normalized by
        // a fixed 40-bin window so multi-kill fights are not diluted by brief
        // reload pauses while short 1.5-3.0 s pokes naturally score lower).
        const SUSTAINED_WIN: usize = 40;
        let best_win_sum = if core_len <= SUSTAINED_WIN {
            slice
                .iter()
                .map(|&v| (f64::from(v) - outside_baseline).max(0.0))
                .sum()
        } else {
            let mut rolling: f64 = slice[..SUSTAINED_WIN]
                .iter()
                .map(|&v| (f64::from(v) - outside_baseline).max(0.0))
                .sum();
            let mut best = rolling;
            for j in SUSTAINED_WIN..core_len {
                rolling += (f64::from(slice[j]) - outside_baseline).max(0.0);
                rolling -= (f64::from(slice[j - SUSTAINED_WIN]) - outside_baseline).max(0.0);
                if rolling > best {
                    best = rolling;
                }
            }
            best
        };
        let sustained_4s_prom = best_win_sum / SUSTAINED_WIN as f64;

        let audio_evidence = if has_audio {
            f64::from(audio_signal[core_start..core_end].iter().sum::<f32>()) / core_len as f64
        } else {
            0.0
        };
        let video_evidence = f64::from(
            video_z[core_start..core_end]
                .iter()
                .map(|&v| soft_cap(v))
                .sum::<f32>(),
        ) / core_len as f64;
        let vocal_evidence = if has_audio {
            f64::from(
                vocal_near[core_start..core_end]
                    .iter()
                    .map(|&v| soft_cap(v))
                    .sum::<f32>(),
            ) / core_len as f64
        } else {
            0.0
        };
        let ocr_peak = f64::from(
            ocr_event[core_start..core_end]
                .iter()
                .copied()
                .fold(0.0_f32, f32::max),
        );
        let yamnet_peak = f64::from(
            (core_start..core_end)
                .map(|j| (ml_combat[j] + ml_reaction_near[j]).min(1.0))
                .fold(0.0_f32, f32::max),
        );
        let live_video_ratio = static_frame[core_start..core_end]
            .iter()
            .filter(|&&s| !s)
            .count() as f64
            / core_len as f64;
        let arc_peak_rms_db = max_rms_db[core_start..core_end]
            .iter()
            .copied()
            .fold(-70.0_f32, f32::max);

        let core_seconds = core_len as f64 * BIN_SECONDS;
        let fraction = core_seconds / total_duration;
        let duration_weight = if core_seconds < 3.5 {
            0.64 + 0.36 * (core_seconds / 3.5)
        } else if core_seconds <= 35.0 {
            1.0
        } else {
            (1.0 - (core_seconds - 35.0) / 90.0).clamp(0.5, 1.0)
        };
        let coverage_weight = if fraction > 0.65 {
            ((0.90 - fraction) / 0.25).clamp(0.1, 1.0)
        } else {
            1.0
        };
        // On long replays (>= 60 s), a brief fragment right at the opening edge
        // is often the tail of an earlier unrelated event cut off by the rolling
        // Instant Replay buffer; discount it so complete engagements rank ahead.
        let core_start_sec = core_start as f64 * BIN_SECONDS;
        let edge_start_weight = if total_duration >= 60.0 && core_start_sec < 10.0 {
            0.62
        } else if total_duration >= 60.0 && core_start_sec < 18.0 {
            0.78
        } else {
            1.0
        };
        // Neutral recency on manual Suggest highlight so mid-clip plays are not
        // penalized behind post-death spectating; gentle tie-breaker only on
        // explicit Quick Clip launches.
        let recency_weight = if instant_replay && total_duration >= 60.0 {
            let mid_frac = ((core_start + core_end) as f64 * 0.5 * BIN_SECONDS / total_duration)
                .clamp(0.0, 1.0);
            0.94 + 0.14 * smoothstep(0.45, 0.90, mid_frac)
        } else {
            1.0
        };
        let vocal_bonus = 1.0 + 0.14 * vocal_evidence.min(1.5);
        let ocr_bonus = 1.0 + 0.26 * ocr_peak.min(1.5);
        let ml_bonus = 1.0 + 0.22 * yamnet_peak.min(1.0);
        let raw_score = (0.15 * prominence + 0.55 * sustained_4s_prom + 0.30 * peak_prominence)
            * duration_weight
            * coverage_weight
            * edge_start_weight
            * vocal_bonus
            * ocr_bonus
            * ml_bonus;
        let score = raw_score * recency_weight;

        candidates.push(CandidateArc {
            core_start,
            core_end,
            raw_score,
            score,
            prominence,
            sustained_prom: sustained_4s_prom,
            peak_prominence,
            peak,
            audio_evidence,
            video_evidence,
            vocal_evidence,
            ocr_peak,
            yamnet_peak,
            live_video_ratio,
            arc_peak_rms_db,
        });
    }

    let candidates_considered = candidates.len();
    if candidates.is_empty() {
        return abstain("No clear highlight found", 0);
    }

    // 7. Strict abstention gate (evaluated per candidate before selecting the
    //    highest-scoring valid arc, so a rejected artifact cannot shadow a real highlight).
    //    Shorter clips (15-25 s) need higher contrast so already-edited clips
    //    are not needlessly cut apart.
    let short_bonus = if total_duration < 25.0 { 0.12 } else { 0.0 };
    let reject_reason = |c: &CandidateArc| -> Option<&'static str> {
        if has_audio {
            if c.arc_peak_rms_db < MIN_AUDIBLE_ARC_PEAK_DB {
                return Some("Candidate audio was too quiet to confirm a highlight");
            }
            if c.live_video_ratio < 0.65 {
                return Some("Activity occurred over mostly static frames");
            }
            if c.peak < 0.85 + short_bonus
                || c.prominence.max(c.sustained_prom) < 0.28 + short_bonus * 0.5
                || c.peak_prominence < 0.55 + short_bonus
            {
                return Some("No moment stood out strongly above the rest of the section");
            }
            // Require real audio dynamics PLUS localized visual contrast, a
            // strong sustained audiovisual climax over live gameplay, OR a
            // verified transient OCR gameplay-event confirmation.
            let bimodal = c.audio_evidence >= 0.42 && c.video_evidence >= 0.35;
            let strong_visual_climax =
                c.video_evidence >= 0.95 && c.audio_evidence >= 0.35 && c.live_video_ratio >= 0.85;
            let strong_live_climax =
                c.audio_evidence >= 1.05 && c.video_evidence >= 0.15 && c.live_video_ratio >= 0.85;
            let ocr_confirmed = c.ocr_peak >= 0.90 && c.live_video_ratio >= 0.80;
            let ml_confirmed =
                c.yamnet_peak >= 0.65 && c.audio_evidence >= 0.85 && c.live_video_ratio >= 0.85;
            if !bimodal
                && !strong_visual_climax
                && !strong_live_climax
                && !ocr_confirmed
                && !ml_confirmed
            {
                return Some("Activity lacked both audio and visual confirmation");
            }
        } else if c.peak < 1.35 || c.prominence < 0.50 || c.peak_prominence < 0.85 {
            return Some("No standout visual event found in silent recording");
        }
        None
    };

    let mut qualifying: Vec<CandidateArc> = candidates
        .iter()
        .filter(|c| reject_reason(c).is_none())
        .cloned()
        .collect();
    qualifying.sort_by(|a, b| b.score.total_cmp(&a.score));

    if qualifying.is_empty() {
        let top_rejected = candidates
            .iter()
            .max_by(|a, b| a.score.total_cmp(&b.score))
            .and_then(reject_reason)
            .unwrap_or("No clear highlight found");
        return abstain(top_rejected, candidates_considered);
    }

    let frame_step = rate.frame_seconds().max(1.0 / 240.0);
    let snap_frame =
        |t: f64| ((t / frame_step).round() * frame_step).clamp(analyzed_start, analyzed_end);

    // 7b & 8. Select up to MAX_SUGGESTIONS distinct, non-overlapping refined
    //         highlights (keeping the highest-scoring pick as primary).
    let mut accepted: Vec<HighlightSuggestion> = Vec::new();
    let mut primary_raw_score: Option<f64> = None;
    let mut first_reject_reason: Option<&'static str> = None;

    for mut cand in qualifying {
        if accepted.len() >= MAX_SUGGESTIONS {
            break;
        }
        // Only add secondary suggestions when their intrinsic strength is
        // genuinely competitive with the primary highlight (or strongly
        // confirmed by a transient OCR play event or YAMNet combat climax),
        // avoiding timeline clutter from minor skirmishes or ambient spikes.
        if let (Some(primary), Some(p_raw)) = (accepted.first(), primary_raw_score) {
            let ocr_secondary =
                cand.ocr_peak >= 0.85 && cand.score >= (primary.score * 0.38).max(0.72);
            let ml_combat_secondary = cand.yamnet_peak >= 0.70
                && cand.score >= (primary.score * 0.48).max(0.80)
                && cand.prominence >= 0.55
                && cand.audio_evidence >= 1.05
                && cand.video_evidence >= 0.65;
            if !ocr_secondary
                && !ml_combat_secondary
                && (cand.score < (primary.score * 0.55).max(0.85)
                    || cand.raw_score < (p_raw * 0.70).max(0.85)
                    || cand.prominence.max(cand.sustained_prom) < 0.48
                    || (has_audio && (cand.audio_evidence < 0.60 || cand.video_evidence < 0.55)))
            {
                continue;
            }
        }
        let cand_core_start_s = analyzed_start + cand.core_start as f64 * BIN_SECONDS;
        let cand_core_end_s = analyzed_start + cand.core_end as f64 * BIN_SECONDS;
        if accepted
            .iter()
            .any(|s| cand_core_start_s <= s.end + 4.0 && cand_core_end_s >= s.start - 4.0)
        {
            continue;
        }

        // Multi-phase engagement chaining: in longer gameplay replays (e.g. a
        // 3-minute Instant Replay), a single fight often starts with an opening
        // exchange, pauses for repositioning/reloading on live video, and
        // finishes with the climax. Chain immediately preceding live action
        // arcs that do not collide with already-accepted highlights.
        if has_audio && total_duration >= 45.0 {
            let max_chain_bins = ((total_duration * 0.35).min(28.0) / BIN_SECONDS).round() as usize;
            let max_phase_gap_bins = if total_duration >= 90.0 { 85 } else { 75 };
            let mut preceding: Vec<&CandidateArc> = candidates
                .iter()
                .filter(|c| {
                    c.core_end <= cand.core_start
                        && c.arc_peak_rms_db >= MIN_AUDIBLE_ARC_PEAK_DB
                        && c.live_video_ratio >= 0.80
                        && c.audio_evidence >= 0.30
                        && c.video_evidence >= 0.35
                })
                .collect();
            preceding.sort_by(|a, b| b.core_end.cmp(&a.core_end));
            for prev in preceding {
                // Do not chain a later arc backward into an opening-edge scrap
                // from the start of a long rolling replay.
                if total_duration >= 60.0 && prev.core_start < 60 && cand.core_start >= 150 {
                    break;
                }
                let prev_start_s = analyzed_start + prev.core_start as f64 * BIN_SECONDS;
                let cand_end_s = analyzed_start + cand.core_end as f64 * BIN_SECONDS;
                if accepted
                    .iter()
                    .any(|s| prev_start_s <= s.end + 2.0 && cand_end_s >= s.start - 2.0)
                {
                    break;
                }
                let gap = cand.core_start.saturating_sub(prev.core_end);
                if gap > max_phase_gap_bins {
                    break;
                }
                let chained_len = cand.core_end.saturating_sub(prev.core_start);
                if chained_len > max_chain_bins {
                    break;
                }
                let gap_static = gap > 0
                    && static_frame[prev.core_end..cand.core_start]
                        .iter()
                        .filter(|&&s| s)
                        .count()
                        * 3
                        >= gap;
                let gap_dead_quiet = gap >= 40
                    && audio_signal[prev.core_end..cand.core_start]
                        .iter()
                        .filter(|&&a| a < 0.12)
                        .count()
                        * 2
                        >= gap;
                let gap_overlay = gap > 0
                    && overlay_frame[prev.core_end..cand.core_start]
                        .iter()
                        .any(|&l| l);
                if gap_static || gap_dead_quiet || gap_overlay {
                    break;
                }
                cand.core_start = prev.core_start;
            }

            // Forward multi-phase chaining: when a second kill/climax follows
            // within 6.5 s on live non-overlay video (e.g. a quick follow-up
            // elimination in the same fight), keep both phases in one clip.
            let max_fwd_gap_bins = 65_usize;
            let mut following: Vec<&CandidateArc> = candidates
                .iter()
                .filter(|c| {
                    c.core_start >= cand.core_end
                        && c.arc_peak_rms_db >= MIN_AUDIBLE_ARC_PEAK_DB
                        && c.live_video_ratio >= 0.80
                        && (c.audio_evidence >= 0.40 || c.ocr_peak >= 0.85)
                        && (c.video_evidence >= 0.40 || c.ocr_peak >= 0.85)
                })
                .collect();
            following.sort_by_key(|a| a.core_start);
            for next in following {
                let next_end_s = analyzed_start + next.core_end as f64 * BIN_SECONDS;
                let cand_start_s = analyzed_start + cand.core_start as f64 * BIN_SECONDS;
                if accepted
                    .iter()
                    .any(|s| cand_start_s <= s.end + 2.0 && next_end_s >= s.start - 2.0)
                {
                    break;
                }
                let gap = next.core_start.saturating_sub(cand.core_end);
                if gap > max_fwd_gap_bins {
                    break;
                }
                let chained_len = next.core_end.saturating_sub(cand.core_start);
                if chained_len > max_chain_bins {
                    break;
                }
                let gap_static = gap > 0
                    && static_frame[cand.core_end..next.core_start]
                        .iter()
                        .filter(|&&s| s)
                        .count()
                        * 3
                        >= gap;
                let gap_overlay = gap > 0
                    && overlay_frame[cand.core_end..next.core_start]
                        .iter()
                        .any(|&l| l);
                if gap_static || gap_overlay {
                    break;
                }
                cand.core_end = next.core_end;
            }
        }

        let (start_bin, end_bin) = refine_boundaries(
            cand.core_start,
            cand.core_end,
            n,
            &combined,
            &audio_signal,
            &vad,
            &scene_cut,
            &static_frame,
            &overlay_frame,
        );

        let start = snap_frame(analyzed_start + start_bin as f64 * BIN_SECONDS);
        let end = snap_frame(analyzed_start + end_bin as f64 * BIN_SECONDS);
        let suggested_duration = end - start;

        if suggested_duration < 3.5 {
            first_reject_reason
                .get_or_insert("Candidate highlight was too short after boundary refinement");
            continue;
        }
        if suggested_duration / total_duration >= 0.88 {
            first_reject_reason
                .get_or_insert("Highlight spans nearly the entire section; no trim suggested");
            continue;
        }
        // On long replays (>= 60 s), skip secondary suggestions anchored to the
        // very start of the rolling buffer (truncated remnants of an earlier fight).
        if !accepted.is_empty() && total_duration >= 60.0 && start <= analyzed_start + 3.0 {
            continue;
        }
        if accepted
            .iter()
            .any(|s| start < s.end + 1.5 && end > s.start - 1.5)
        {
            continue;
        }

        let start_speech_level = f64::from(vad[start_bin.min(n - 1)]);
        let end_speech_level = f64::from(vad[end_bin.saturating_sub(1).min(n - 1)]);

        if primary_raw_score.is_none() {
            primary_raw_score = Some(cand.raw_score);
        }
        accepted.push(HighlightSuggestion {
            start,
            end,
            core_start: analyzed_start + cand.core_start as f64 * BIN_SECONDS,
            core_end: analyzed_start + cand.core_end as f64 * BIN_SECONDS,
            score: cand.score,
            prominence: cand.prominence,
            audio_evidence: cand.audio_evidence,
            video_evidence: cand.video_evidence,
            vocal_evidence: cand.vocal_evidence,
            start_speech_level,
            end_speech_level,
        });
    }

    if accepted.is_empty() {
        return abstain(
            first_reject_reason.unwrap_or("No clear highlight found"),
            candidates_considered,
        );
    }

    let primary = accepted[0].clone();
    accepted.sort_by(|a, b| a.start.total_cmp(&b.start));
    let activity_curve = downsample_activity_curve(&combined, ACTIVITY_CURVE_SAMPLES);

    HighlightReport {
        suggestion: Some(primary),
        suggestions: accepted,
        activity_curve,
        reason: "Highlight identified".into(),
        analyzed_start,
        analyzed_end,
        audio_streams_analyzed: audio_tracks.len(),
        audio_extract_ms: 0,
        video_extract_ms: 0,
        scoring_ms: 0,
        candidates_considered,
    }
}

fn derive_audio_curves(track: &[AudioBin], n: usize) -> (Vec<f32>, Vec<f32>, Vec<f32>) {
    let mut rms = vec![-70.0_f32; n];
    let mut flux = vec![0.0_f32; n];
    let mut presence = vec![-70.0_f32; n];
    let mut low = vec![-70.0_f32; n];
    let mut raw_vad = vec![0.0_f32; n];

    for i in 0..n {
        if let Some(b) = track.get(i) {
            rms[i] = b.rms_db;
            flux[i] = b.flux;
            presence[i] = b.presence_db;
            low[i] = b.low_db;
        }
    }

    let rms_floor = percentile(&rms, 0.20).clamp(-65.0, -24.0);
    let mut rms_clean = rms.clone();
    let mut flux_clean = flux.clone();
    for i in 0..n {
        if let Some(b) = track.get(i)
            && b.crest > 9.5
            && b.rms_db > rms_floor + 8.0
        {
            let prev_quiet = i == 0
                || rms[i.saturating_sub(2)..i]
                    .iter()
                    .all(|&r| r < b.rms_db - 10.0);
            let next_quiet = i + 1 >= n
                || rms[(i + 1).min(n)..(i + 3).min(n)]
                    .iter()
                    .all(|&r| r < b.rms_db - 10.0);
            if prev_quiet && next_quiet {
                let neighbor = if i > 0 { rms[i - 1] } else { rms_floor };
                rms_clean[i] = neighbor;
                flux_clean[i] = 0.0;
            }
        }
    }

    let p95_rms = percentile(&rms_clean, 0.95);
    if p95_rms < MIN_AUDIBLE_TRACK_P95_DB {
        return (vec![0.0; n], vec![0.0; n], vec![0.0; n]);
    }

    for i in 0..n {
        if let Some(b) = track.get(i) {
            let audible = rms_clean[i] > (rms_floor + 6.0).max(-44.0);
            let tonal_speech = b.speech_ratio > 0.42 && b.flatness < 0.42 && b.crest < 11.0;
            if audible && tonal_speech {
                let strength = ((rms_clean[i] - (rms_floor + 6.0)) / 14.0).clamp(0.25, 1.0);
                raw_vad[i] = strength;
            }
        }
    }

    let mut vad = raw_vad.clone();
    let mut hold = 0.0_f32;
    let mut hold_bins = 0_usize;
    for i in 0..n {
        if raw_vad[i] >= 0.25 {
            hold = raw_vad[i];
            hold_bins = 3;
            vad[i] = raw_vad[i];
        } else if hold_bins > 0 {
            hold_bins -= 1;
            hold *= 0.78;
            vad[i] = hold;
        }
    }
    let vad_snapshot = vad.clone();
    for i in 0..n.saturating_sub(1) {
        vad[i] = vad[i].max(vad_snapshot[i + 1] * 0.65);
    }

    let rms_smooth = smooth_triangular(&rms_clean, 7);
    let flux_smooth = smooth_triangular(&flux_clean, 7);
    let low_smooth = smooth_triangular(&low, 7);

    let rms_z = robust_positive_z(&rms_smooth, 2.5);
    let flux_z = robust_positive_z(&flux_smooth, 0.025);
    let low_z = robust_positive_z(&low_smooth, 3.0);

    let mut audio_z = vec![0.0_f32; n];
    for i in 0..n {
        // Penalize steady broadband noise (fan/wind/static hum) with high spectral
        // flatness AND low spectral onset flux, while preserving broadband combat
        // transients (gunshots, explosions, shield cracks) that carry strong flux.
        let flatness_penalty = track.get(i).map_or(1.0, |b| {
            if b.flatness > 0.58 && flux_z[i] < 1.2 {
                0.48
            } else {
                1.0
            }
        });
        audio_z[i] = (0.42 * rms_z[i] + 0.43 * flux_z[i] + 0.15 * low_z[i]) * flatness_penalty;
    }

    let speech_rms: Vec<f32> = (0..n)
        .filter(|&i| raw_vad[i] >= 0.25)
        .map(|i| rms_clean[i])
        .collect();
    let speech_pres: Vec<f32> = (0..n)
        .filter(|&i| raw_vad[i] >= 0.25)
        .map(|i| presence[i])
        .collect();

    let mut vocal_raw = vec![0.0_f32; n];
    if speech_rms.len() >= 10 {
        let base_rms = percentile(&speech_rms, 0.50);
        let base_pres = percentile(&speech_pres, 0.50);
        for i in 0..n {
            if raw_vad[i] >= 0.25 {
                let dr = ((rms_clean[i] - base_rms) / 5.0).max(0.0);
                let dp = ((presence[i] - base_pres) / 6.0).max(0.0);
                vocal_raw[i] = (0.6 * dr + 0.4 * dp).min(4.0);
            }
        }
    }
    let vocal_z = smooth_triangular(&vocal_raw, 6);

    (audio_z, vocal_z, vad)
}

#[allow(clippy::too_many_arguments)]
fn refine_boundaries(
    core_start: usize,
    core_end: usize,
    n: usize,
    combined: &[f32],
    audio_signal: &[f32],
    vad: &[f32],
    scene_cut: &[bool],
    static_frame: &[bool],
    overlay_frame: &[bool],
) -> (usize, usize) {
    let total_bins = n as f64;

    // Buildup: walk backward from `core_start` across immediately preceding
    // opening shots, approach audio, or setup speech (bridging brief <= 1.0 s
    // pauses between an opening shot and the main core) so the highlight does
    // not open mid-action on frame 1 (mirroring the aftermath extension below).
    let mut resolved_start = core_start.min(n.saturating_sub(1));
    let min_walk_start = resolved_start.saturating_sub(45);
    while resolved_start > min_walk_start {
        let prev = resolved_start - 1;
        if overlay_frame[prev] || static_frame[prev] {
            break;
        }
        if vad[prev] > 0.25 || combined[prev] > 0.28 || audio_signal[prev] > 0.50 {
            resolved_start = prev;
        } else {
            let look_lo = prev.saturating_sub(10).max(min_walk_start);
            let bridge_hit = (look_lo..prev).rev().find(|&j| {
                !overlay_frame[j]
                    && !static_frame[j]
                    && (combined[j] > 0.34 || audio_signal[j] > 0.55)
            });
            if let Some(hit) = bridge_hit
                && !(hit..prev).any(|j| overlay_frame[j] || static_frame[j])
            {
                resolved_start = hit;
            } else {
                break;
            }
        }
    }

    let (ideal_lead, min_lead, mut max_lead) = if total_bins >= 900.0 {
        (65_usize, 38_usize, 100_usize)
    } else if total_bins >= 600.0 {
        (55_usize, 30_usize, 90_usize)
    } else {
        (
            (total_bins * 0.12).clamp(25.0, 44.0) as usize,
            20_usize,
            70_usize,
        )
    };

    let nominal_start = resolved_start.saturating_sub(ideal_lead);
    if vad[nominal_start.min(n - 1)] > 0.25 {
        max_lead = max_lead.max(115);
    }

    let mut search_lo = resolved_start.saturating_sub(max_lead);
    let mut search_hi = resolved_start.saturating_sub(min_lead).max(search_lo);
    let mut ideal_start = resolved_start.saturating_sub(ideal_lead);
    // Do not pull a preceding death/spectator/menu overlay into the buildup.
    if let Some(overlay_pos) = (search_lo..resolved_start)
        .rev()
        .find(|&t| overlay_frame[t])
    {
        let after_overlay = (overlay_pos + 1).min(resolved_start);
        search_lo = search_lo.max(after_overlay);
        search_hi = search_hi.max(search_lo);
        ideal_start = ideal_start.clamp(search_lo, search_hi);
    }

    let mut best_start = ideal_start;
    let mut best_start_cost = f64::INFINITY;
    for t in search_lo..=search_hi {
        let speech_cut = f64::from(vad[t]);
        let pre_speech = if t > 0 { f64::from(vad[t - 1]) } else { 0.0 };
        let mid_phrase = (speech_cut * pre_speech).sqrt();
        // Penalize starting directly on active gunfire or high energy over the
        // opening 1.6 s so frame 1 gives a clean breath of visual buildup.
        let win_end = (t + 16).min(n);
        let opening_activity = (t..win_end)
            .map(|j| f64::from(combined[j]).max(f64::from(audio_signal[j]) * 0.60))
            .sum::<f64>()
            / (win_end - t).max(1) as f64;
        let distance = (t as f64 - ideal_start as f64).abs() * BIN_SECONDS;
        let cut_bonus = if scene_cut[t] && combined[t] < 0.25 && audio_signal[t] < 0.40 {
            -0.65
        } else {
            0.0
        };
        let static_penalty = if static_frame[t] || overlay_frame[t] {
            0.85
        } else {
            0.0
        };
        let cost = 3.5 * speech_cut
            + 2.0 * mid_phrase
            + 1.60 * opening_activity
            + 0.16 * distance
            + cut_bonus
            + static_penalty;
        if cost < best_start_cost {
            best_start_cost = cost;
            best_start = t;
        }
    }
    // Avoid leaving an awkward tiny < 1.5 s stub at the very start of the clip.
    if best_start <= 15 && !static_frame[0] && !overlay_frame[0] {
        best_start = 0;
    }

    // Aftermath: let ongoing gunshots, vocal reactions, or secondary action
    // resolve before placing the exit window, stopping if a transient death or
    // spectator letterbox overlay begins.
    let mut resolved_end = core_end.min(n);
    let max_extend = (core_end + 65).min(n);
    while resolved_end < max_extend
        && !overlay_frame[resolved_end]
        && (vad[resolved_end] > 0.25
            || combined[resolved_end] > 0.40
            || audio_signal[resolved_end] > 0.55)
    {
        resolved_end += 1;
    }

    let core_len_bins = core_end.saturating_sub(core_start);
    let ideal_tail = if core_len_bins >= 100 {
        24_usize
    } else {
        (total_bins * 0.12).clamp(25.0, 45.0) as usize
    };
    let min_tail = 12_usize;
    let mut max_tail = if core_len_bins >= 100 {
        42_usize
    } else {
        65_usize
    };
    let nominal_end = (resolved_end + ideal_tail).min(n);
    if nominal_end < n && vad[nominal_end.saturating_sub(1)] > 0.25 {
        max_tail = 95;
    }

    let mut end_lo = (resolved_end + min_tail).min(n);
    let mut end_hi = (resolved_end + max_tail).min(n);
    let mut ideal_end = (resolved_end + ideal_tail).min(n);
    if let Some(overlay_at) = (resolved_end..end_hi).find(|&t| overlay_frame[t]) {
        // Stop cleanly right at the transition into a death/spectator overlay.
        end_hi = overlay_at.max(resolved_end + 3).min(n);
        end_lo = end_lo.min(end_hi);
        ideal_end = ideal_end.min(end_hi);
    }

    let mut best_end = ideal_end;
    let mut best_end_cost = f64::INFINITY;
    for t in end_lo..=end_hi {
        let idx = t.saturating_sub(1).min(n - 1);
        let speech_cut = f64::from(vad[idx]);
        let next_speech = if t < n { f64::from(vad[t]) } else { 0.0 };
        let mid_phrase = (speech_cut * next_speech).sqrt();
        let activity = f64::from(combined[idx]).max(f64::from(audio_signal[idx]) * 0.65);
        let distance = (t as f64 - ideal_end as f64).abs() * BIN_SECONDS;
        let cut_bonus = if t < n && (scene_cut[t] || overlay_frame[t]) {
            -0.85
        } else {
            0.0
        };
        let overlay_penalty = if overlay_frame[idx] { 1.25 } else { 0.0 };
        let cost = 4.0 * speech_cut
            + 2.2 * mid_phrase
            + 1.3 * activity
            + 0.15 * distance
            + cut_bonus
            + overlay_penalty;
        if cost < best_end_cost {
            best_end_cost = cost;
            best_end = t;
        }
    }
    // Avoid shaving off only a tiny < 2.5 s tail at the very end of the clip
    // (especially important for Instant Replay clips saved right after an event).
    if n.saturating_sub(best_end) <= 25 && !static_frame[n - 1] && !overlay_frame[n - 1] {
        best_end = n;
    }

    (best_start, best_end.max(best_start + 1))
}

fn soft_cap(z: f32) -> f32 {
    if z <= 0.0 { 0.0 } else { 3.5 * (z / (z + 2.0)) }
}

fn smoothstep(edge0: f64, edge1: f64, x: f64) -> f64 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn downsample_activity_curve(combined: &[f32], target: usize) -> Vec<u8> {
    if combined.is_empty() || target == 0 {
        return Vec::new();
    }
    let max_val = combined.iter().copied().fold(0.0_f32, f32::max).max(1.0);
    let bins = target.min(combined.len());
    let mut out = Vec::with_capacity(bins);
    for i in 0..bins {
        let lo = (i * combined.len()) / bins;
        let hi = (((i + 1) * combined.len()) / bins)
            .max(lo + 1)
            .min(combined.len());
        let peak = combined[lo..hi].iter().copied().fold(0.0_f32, f32::max);
        let norm = (peak / max_val).clamp(0.0, 1.0);
        out.push((norm * 255.0).round() as u8);
    }
    out
}

fn smooth_triangular(values: &[f32], radius: usize) -> Vec<f32> {
    let n = values.len();
    let mut out = vec![0.0_f32; n];
    for (i, slot) in out.iter_mut().enumerate() {
        let lo = i.saturating_sub(radius);
        let hi = (i + radius + 1).min(n);
        let mut weighted = 0.0_f32;
        let mut total_w = 0.0_f32;
        for (j, &v) in values[lo..hi].iter().enumerate() {
            let dist = (lo + j).abs_diff(i);
            let w = (radius + 1 - dist) as f32;
            weighted += v * w;
            total_w += w;
        }
        *slot = if total_w > 0.0 {
            weighted / total_w
        } else {
            0.0
        };
    }
    out
}

fn percentile(values: &[f32], q: f32) -> f32 {
    if values.is_empty() {
        return 0.0;
    }
    let mut sorted: Vec<f32> = values.iter().copied().filter(|v| v.is_finite()).collect();
    if sorted.is_empty() {
        return 0.0;
    }
    sorted.sort_by(|a, b| a.total_cmp(b));
    let idx = ((sorted.len() - 1) as f32 * q.clamp(0.0, 1.0)).round() as usize;
    sorted[idx]
}

fn robust_positive_z(values: &[f32], floor_scale: f32) -> Vec<f32> {
    let med = percentile(values, 0.50);
    let deviations: Vec<f32> = values.iter().map(|v| (v - med).abs()).collect();
    let mad = percentile(&deviations, 0.50) * 1.4826;
    let scale = mad.max(floor_scale);
    values
        .iter()
        .map(|v| ((v - med) / scale).max(0.0))
        .collect()
}

fn robust_positive_z_masked(values: &[f32], mask: &[bool], floor_scale: f32) -> Vec<f32> {
    let active: Vec<f32> = values
        .iter()
        .enumerate()
        .filter_map(|(idx, &v)| mask.get(idx).copied().unwrap_or(false).then_some(v))
        .collect();
    if active.is_empty() {
        return vec![0.0; values.len()];
    }
    let med = percentile(&active, 0.50);
    let deviations: Vec<f32> = active.iter().map(|v| (v - med).abs()).collect();
    let mad = percentile(&deviations, 0.50) * 1.4826;
    let scale = mad.max(floor_scale);
    values
        .iter()
        .enumerate()
        .map(|(idx, &v)| {
            if mask.get(idx).copied().unwrap_or(false) {
                ((v - med) / scale).max(0.0)
            } else {
                0.0
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fps30() -> FrameRate {
        FrameRate::new(30, 1).unwrap()
    }

    fn calm_audio(n: usize) -> Vec<AudioBin> {
        vec![
            AudioBin {
                rms_db: -30.0,
                crest: 3.5,
                speech_ratio: 0.25,
                presence_db: -40.0,
                low_db: -34.0,
                flux: 0.015,
                flatness: 0.35,
            };
            n
        ]
    }

    fn calm_video(n: usize) -> Vec<VideoBin> {
        vec![
            VideoBin {
                global_diff: 0.025,
                local_action: 0.022,
                luma_flash: 0.0,
                color_flash: 0.0,
                hud_burst: 0.0,
                center_focus: 0.0,
                letterboxed: false,
                scene_cut: false,
                static_frame: false,
            };
            n
        ]
    }

    #[test]
    fn detects_sustained_audiovisual_highlight_with_setup_and_aftermath() {
        let n = 600; // 60 s
        let mut audio = calm_audio(n);
        let mut video = calm_video(n);
        for i in 320..400 {
            audio[i].rms_db = -14.0;
            audio[i].flux = 0.22;
            audio[i].low_db = -16.0;
            video[i].global_diff = 0.14;
            video[i].local_action = 0.18;
        }
        for bin in &mut audio[370..420] {
            bin.rms_db = -12.0;
            bin.speech_ratio = 0.72;
            bin.flatness = 0.18;
            bin.presence_db = -16.0;
        }
        let report = analyze_features(&[audio], &video, 0.0, 60.0, fps30());
        let suggestion = report
            .suggestion
            .expect("Expected clear highlight suggestion");
        assert!(
            suggestion.start <= 31.0 && suggestion.start >= 25.0,
            "Start should include setup lead-in: {suggestion:?}"
        );
        assert!(
            suggestion.end >= 42.5 && suggestion.end <= 49.0,
            "End should clear post-climax speech and aftermath: {suggestion:?}"
        );
        assert!(
            suggestion.end_speech_level < 0.25,
            "End must not cut through active reaction speech: {suggestion:?}"
        );
    }

    #[test]
    fn abstains_on_flat_uniform_recording() {
        let n = 600;
        let report = analyze_features(&[calm_audio(n)], &calm_video(n), 0.0, 60.0, fps30());
        assert!(
            report.suggestion.is_none(),
            "Flat recording must abstain: {report:?}"
        );
    }

    #[test]
    fn abstains_on_loud_audio_over_static_screen() {
        let n = 600;
        let mut audio = calm_audio(n);
        let mut video = calm_video(n);
        for v in &mut video {
            v.global_diff = 0.002;
            v.local_action = 0.002;
            v.static_frame = true;
        }
        for bin in &mut audio[250..300] {
            bin.rms_db = -8.0;
            bin.flux = 0.30;
        }
        let report = analyze_features(&[audio], &video, 0.0, 60.0, fps30());
        assert!(
            report.suggestion.is_none(),
            "Loud audio over static screen must abstain: {report:?}"
        );
    }

    #[test]
    fn abstains_on_quiet_background_hum_screen_recording() {
        let n = 400;
        let mut audio = vec![
            AudioBin {
                rms_db: -50.0,
                crest: 3.0,
                speech_ratio: 0.2,
                presence_db: -55.0,
                low_db: -52.0,
                flux: 0.004,
                flatness: 0.4,
            };
            n
        ];
        let mut video = calm_video(n);
        for i in 50..100 {
            audio[i].rms_db = -36.0;
            audio[i].flux = 0.05;
            video[i].local_action = 0.15;
        }
        let report = analyze_features(&[audio], &video, 0.0, 40.0, fps30());
        assert!(
            report.suggestion.is_none(),
            "Quiet background hum must abstain: {report:?}"
        );
    }

    #[test]
    fn abstains_on_bare_scene_cuts_without_sustained_action() {
        let n = 600;
        let audio = calm_audio(n);
        let mut video = calm_video(n);
        for &cut in &[150, 300, 450] {
            video[cut].global_diff = 0.45;
            video[cut].local_action = 0.45;
            video[cut].scene_cut = true;
        }
        let report = analyze_features(&[audio], &video, 0.0, 60.0, fps30());
        assert!(
            report.suggestion.is_none(),
            "Isolated scene cuts alone must abstain: {report:?}"
        );
    }

    #[test]
    fn avoids_cutting_mid_dialogue_on_entry_and_exit() {
        let n = 600;
        let mut audio = calm_audio(n);
        let mut video = calm_video(n);
        for bin in &mut audio[270..315] {
            bin.rms_db = -20.0;
            bin.speech_ratio = 0.78;
            bin.flatness = 0.15;
            bin.presence_db = -26.0;
        }
        for i in 320..380 {
            audio[i].rms_db = -13.0;
            audio[i].flux = 0.24;
            video[i].global_diff = 0.14;
            video[i].local_action = 0.19;
        }
        for bin in &mut audio[380..430] {
            bin.rms_db = -15.0;
            bin.speech_ratio = 0.76;
            bin.flatness = 0.16;
            bin.presence_db = -18.0;
        }
        let report = analyze_features(&[audio], &video, 0.0, 60.0, fps30());
        let suggestion = report.suggestion.expect("Expected highlight");
        assert!(
            suggestion.start <= 27.0,
            "Start should step before the setup sentence rather than cutting mid-sentence: {suggestion:?}"
        );
        assert!(
            suggestion.end >= 43.3,
            "End should wait for reaction sentence to finish: {suggestion:?}"
        );
        assert!(suggestion.start_speech_level < 0.25);
        assert!(suggestion.end_speech_level < 0.25);
    }

    #[test]
    fn abstains_on_isolated_mic_bump() {
        let n = 600;
        let mut audio = calm_audio(n);
        let mut video = calm_video(n);
        audio[300].rms_db = -2.0;
        audio[300].crest = 14.0;
        audio[300].flux = 0.6;
        video[300].local_action = 0.2;
        let report = analyze_features(&[audio], &video, 0.0, 60.0, fps30());
        assert!(
            report.suggestion.is_none(),
            "Single-bin mic bump must abstain: {report:?}"
        );
    }

    #[test]
    fn abstains_on_loud_audio_over_calm_video_without_visual_contrast() {
        let n = 600;
        let mut audio = calm_audio(n);
        let video = calm_video(n);
        for bin in &mut audio[250..300] {
            bin.rms_db = -12.0;
            bin.flux = 0.22;
        }
        let report = analyze_features(&[audio], &video, 0.0, 60.0, fps30());
        assert!(
            report.suggestion.is_none(),
            "Audio burst with zero visual contrast must abstain: {report:?}"
        );
    }

    #[test]
    fn audio_guided_windows_skip_idle_stretches_and_detect_masked_highlight() {
        let n = 1800; // 180 s replay
        let mut audio = calm_audio(n);
        let mut video = calm_video(n);
        for i in 1400..1500 {
            audio[i].rms_db = -12.0;
            audio[i].flux = 0.25;
            video[i].global_diff = 0.16;
            video[i].local_action = 0.22;
        }
        let windows = select_audio_video_windows(&[audio.clone()], 180.0, n);
        let covered: f64 = windows.iter().map(|(s, e)| e - s).sum();
        assert!(
            covered < 85.0,
            "Expected audio-guided windowing to skip long calm stretches, covered {covered:.1}s: {windows:?}"
        );
        let mut masked_video = vec![VideoBin::default(); n];
        let mut mask = vec![false; n];
        for (s, e) in &windows {
            let lo = ((*s / BIN_SECONDS).floor() as usize).min(n);
            let hi = ((*e / BIN_SECONDS).ceil() as usize).min(n);
            for i in lo..hi {
                masked_video[i] = video[i];
                mask[i] = true;
            }
        }
        let report = analyze_features_masked(
            &[audio],
            &masked_video,
            Some(&mask),
            0.0,
            180.0,
            fps30(),
            false,
        );
        let suggestion = report
            .suggestion
            .expect("Expected highlight inside audio-guided windows");
        assert!(
            suggestion.start <= 140.0 && suggestion.end >= 150.0,
            "Expected suggestion to bracket 140..150 s climax: {suggestion:?}"
        );
    }

    #[test]
    fn masked_analysis_still_abstains_on_static_screen_recordings() {
        let n = 1200; // 120 s
        let mut audio = calm_audio(n);
        let mut video = vec![
            VideoBin {
                static_frame: true,
                ..Default::default()
            };
            n
        ];
        for bin in &mut audio[500..560] {
            bin.rms_db = -14.0;
            bin.flux = 0.20;
        }
        let windows = select_audio_video_windows(&[audio.clone()], 120.0, n);
        let mut mask = vec![false; n];
        for (s, e) in &windows {
            let lo = ((*s / BIN_SECONDS).floor() as usize).min(n);
            let hi = ((*e / BIN_SECONDS).ceil() as usize).min(n);
            for slot in &mut mask[lo..hi] {
                *slot = true;
            }
        }
        // Leave frames static inside the decoded windows.
        video[0].static_frame = true;
        let report =
            analyze_features_masked(&[audio], &video, Some(&mask), 0.0, 120.0, fps30(), false);
        assert!(
            report.suggestion.is_none(),
            "Static screen recording must abstain under masked decoding: {report:?}"
        );
    }

    #[test]
    fn detects_multiple_distinct_highlights_chronologically_and_deprioritizes_t0_edge() {
        let n = 1800; // 180 s
        let mut audio = calm_audio(n);
        let mut video = calm_video(n);
        // Opening edge spike right at t=1..4 s
        for i in 10..40 {
            audio[i].rms_db = -12.0;
            audio[i].flux = 0.22;
            video[i].global_diff = 0.16;
            video[i].local_action = 0.22;
        }
        // Distinct mid-replay engagement at 60..70 s
        for i in 600..700 {
            audio[i].rms_db = -12.0;
            audio[i].flux = 0.24;
            video[i].global_diff = 0.16;
            video[i].local_action = 0.22;
        }
        // Distinct late-replay engagement at 130..142 s
        for i in 1300..1420 {
            audio[i].rms_db = -11.0;
            audio[i].flux = 0.26;
            video[i].global_diff = 0.18;
            video[i].local_action = 0.25;
        }
        let report = analyze_features(&[audio], &video, 0.0, 180.0, fps30());
        assert!(
            report.suggestions.len() >= 2,
            "Expected multiple distinct highlights: {report:?}"
        );
        for pair in report.suggestions.windows(2) {
            assert!(
                pair[0].end <= pair[1].start,
                "Suggestions must be chronological and non-overlapping: {:?}",
                report.suggestions
            );
        }
        let primary = report.suggestion.expect("Expected primary suggestion");
        assert!(
            primary.start >= 120.0,
            "Late sustained fight should outrank t=0 edge spike: {primary:?}"
        );
        assert!(
            !report.activity_curve.is_empty(),
            "Expected downsampled activity curve on detected highlight"
        );
    }

    #[test]
    fn rgb_color_and_hud_bursts_register_above_uniform_camera_pan() {
        let mut base = vec![0_u8; VIDEO_FRAME_BYTES];
        for y in 0..VIDEO_HEIGHT {
            for x in 0..VIDEO_WIDTH {
                let idx = (y * VIDEO_WIDTH + x) * VIDEO_CHANNELS;
                let v = ((x * 3 + y * 5) % 120 + 40) as u8;
                base[idx] = v;
                base[idx + 1] = v;
                base[idx + 2] = v;
            }
        }
        // Frame A: uniform camera pan (shift gray pattern slightly everywhere, no vivid flash).
        let mut panned = vec![0_u8; VIDEO_FRAME_BYTES];
        for y in 0..VIDEO_HEIGHT {
            for x in 0..VIDEO_WIDTH {
                let idx = (y * VIDEO_WIDTH + x) * VIDEO_CHANNELS;
                let v = (((x + 6) * 3 + y * 5) % 120 + 40) as u8;
                panned[idx] = v;
                panned[idx + 1] = v;
                panned[idx + 2] = v;
            }
        }
        // Frame B: steady camera with a vivid gold/red elimination banner in lower-center HUD
        // and a bright hitmarker burst near center reticle.
        let mut elim = base.clone();
        for y in 58..74 {
            for x in 50..110 {
                let idx = (y * VIDEO_WIDTH + x) * VIDEO_CHANNELS;
                elim[idx] = 245;
                elim[idx + 1] = 185;
                elim[idx + 2] = 25;
            }
        }
        for y in 36..54 {
            for x in 68..92 {
                let idx = (y * VIDEO_WIDTH + x) * VIDEO_CHANNELS;
                elim[idx] = 240;
                elim[idx + 1] = 45;
                elim[idx + 2] = 45;
            }
        }
        let (h0, b0) = rgb_luma_stats(&base);
        let (hp, bp) = rgb_luma_stats(&panned);
        let (he, be) = rgb_luma_stats(&elim);
        let pan_bin = compute_video_bin_rgb(&base, &panned, &h0, &hp, b0, bp);
        let elim_bin = compute_video_bin_rgb(&base, &elim, &h0, &he, b0, be);
        assert!(
            elim_bin.color_flash > pan_bin.color_flash + 0.04,
            "Vivid HUD/hitmarker flash should exceed uniform pan: elim={elim_bin:?} pan={pan_bin:?}"
        );
        assert!(
            elim_bin.hud_burst > pan_bin.hud_burst + 0.05,
            "HUD elimination banner should drive hud_burst: elim={elim_bin:?} pan={pan_bin:?}"
        );
        assert!(
            elim_bin.center_focus > pan_bin.center_focus + 0.05,
            "Center-reticle burst should drive center_focus: elim={elim_bin:?} pan={pan_bin:?}"
        );
    }

    #[test]
    fn instant_replay_recency_breaks_ties_toward_late_clutch_without_hiding_early_plays() {
        let n = 1800; // 180 s
        let mut audio = calm_audio(n);
        let mut video = calm_video(n);
        // Two identical engagements: one early (35..43 s), one late (145..153 s).
        for &(lo, hi) in &[(350, 430), (1450, 1530)] {
            for i in lo..hi {
                audio[i].rms_db = -12.0;
                audio[i].flux = 0.24;
                video[i].global_diff = 0.14;
                video[i].local_action = 0.20;
                video[i].color_flash = 0.06;
            }
        }
        let report = analyze_features_masked(&[audio], &video, None, 0.0, 180.0, fps30(), true);
        assert_eq!(report.suggestions.len(), 2);
        let primary = report.suggestion.expect("Expected primary highlight");
        assert!(
            primary.start >= 135.0,
            "Late replay engagement should win tie-breaker: {primary:?}"
        );
    }

    #[test]
    fn discounts_transient_letterbox_overlays_and_stops_boundary_before_overlay() {
        let n = 1200; // 120 s
        let mut audio = calm_audio(n);
        let mut video = calm_video(n);
        // Real gameplay fight at 40..50 s.
        for i in 400..500 {
            audio[i].rms_db = -13.0;
            audio[i].flux = 0.24;
            video[i].global_diff = 0.15;
            video[i].local_action = 0.20;
        }
        // Death/spectator letterbox overlay from 52..120 s with a loud
        // spectator/menu spike at 90..100 s.
        for v in &mut video[520..n] {
            v.letterboxed = true;
            v.global_diff = 0.12;
            v.local_action = 0.14;
        }
        for i in 900..1000 {
            audio[i].rms_db = -10.0;
            audio[i].flux = 0.28;
            video[i].local_action = 0.26;
        }
        let report = analyze_features(&[audio], &video, 0.0, 120.0, fps30());
        let primary = report
            .suggestion
            .expect("Expected real gameplay highlight before spectator overlay");
        assert_eq!(
            report.suggestions.len(),
            1,
            "Transient letterboxed spectator segment must not be suggested: {:?}",
            report.suggestions
        );
        assert!(
            primary.start <= 40.0 && primary.end <= 53.0,
            "Boundary should bracket 40..50 s fight and stop before 52 s overlay: {primary:?}"
        );
    }

    #[test]
    fn preserves_full_length_letterboxed_21_9_recordings() {
        let n = 600; // 60 s
        let mut audio = calm_audio(n);
        let mut video = calm_video(n);
        for v in &mut video {
            v.letterboxed = true;
        }
        for i in 280..360 {
            audio[i].rms_db = -12.0;
            audio[i].flux = 0.25;
            video[i].global_diff = 0.15;
            video[i].local_action = 0.22;
        }
        let report = analyze_features(&[audio], &video, 0.0, 60.0, fps30());
        let primary = report
            .suggestion
            .expect("Full-length 21:9 letterboxed video must still detect highlights");
        assert!(
            primary.start <= 28.0 && primary.end >= 36.0,
            "Expected highlight around 28..36 s in 21:9 recording: {primary:?}"
        );
    }

    #[test]
    fn ocr_play_confirmation_lifts_quiet_play_and_suppresses_spectator_overlay() {
        let n = 1200; // 120 s
        let mut audio = calm_audio(n);
        let mut video = calm_video(n);
        // Subtle play at 35..43 s (moderate audio + live motion + OCR ELIMINATED).
        for i in 350..430 {
            audio[i].rms_db = -21.0;
            audio[i].flux = 0.08;
            video[i].global_diff = 0.12;
            video[i].local_action = 0.10;
        }
        // Loud false spike at 80..90 s during OCR-detected SPECTATING overlay.
        for i in 800..900 {
            audio[i].rms_db = -10.0;
            audio[i].flux = 0.28;
            video[i].global_diff = 0.16;
            video[i].local_action = 0.24;
        }
        let mut ocr = crate::ocr_scan::OcrTimeline {
            event_signal: vec![0.0; n],
            negative_overlay: vec![false; n],
        };
        for slot in &mut ocr.event_signal[380..425] {
            *slot = 1.4;
        }
        for slot in &mut ocr.negative_overlay[700..n] {
            *slot = true;
        }
        let report = analyze_features_full(
            &[audio],
            &video,
            None,
            Some(&ocr),
            None,
            0.0,
            120.0,
            fps30(),
            false,
        );
        let primary = report
            .suggestion
            .expect("Expected OCR-confirmed play at 35..43 s");
        assert_eq!(report.suggestions.len(), 1);
        assert!(
            primary.start <= 38.0 && primary.end <= 52.0,
            "Expected play at 35..43 s and suppression of spectator overlay: {primary:?}"
        );
    }

    #[test]
    fn yamnet_combat_outranks_equal_loudness_mundane_noise() {
        let n = 1200; // 120 s
        let mut audio = calm_audio(n);
        let mut video = calm_video(n);
        // Two equal-DSP arcs: mundane looting/wind at 30..36 s vs gunfire at 80..86 s.
        for &(lo, hi) in &[(300, 360), (800, 860)] {
            for i in lo..hi {
                audio[i].rms_db = -13.0;
                audio[i].flux = 0.22;
                video[i].global_diff = 0.14;
                video[i].local_action = 0.18;
            }
        }
        let mut ym = crate::yamnet::YamnetTimeline {
            combat_prob: vec![0.0; n],
            reaction_prob: vec![0.0; n],
            mundane_prob: vec![0.0; n],
        };
        for slot in &mut ym.mundane_prob[300..360] {
            *slot = 0.85;
        }
        for slot in &mut ym.combat_prob[800..860] {
            *slot = 0.90;
        }
        let report = analyze_features_full(
            &[audio],
            &video,
            None,
            None,
            Some(&ym),
            0.0,
            120.0,
            fps30(),
            false,
        );
        let primary = report
            .suggestion
            .expect("Expected YAMNet-confirmed highlight");
        assert!(
            primary.start >= 72.0,
            "YAMNet combat arc should outrank mundane noise arc: {primary:?}"
        );
    }

    #[test]
    fn start_boundary_preserves_buildup_before_opening_action_and_flashes() {
        let n = 1200; // 120 s
        let mut audio = calm_audio(n);
        let mut video = calm_video(n);
        // Subtle opening approach/shots at 57..60 s followed by main climax at 60..67 s,
        // plus a bright flash/scene_cut right at 59.0 s that must not pull the start forward.
        for i in 570..600 {
            audio[i].rms_db = -17.0;
            audio[i].flux = 0.14;
            video[i].global_diff = 0.09;
            video[i].local_action = 0.08;
        }
        video[590].scene_cut = true;
        for i in 600..670 {
            audio[i].rms_db = -11.0;
            audio[i].flux = 0.28;
            video[i].global_diff = 0.16;
            video[i].local_action = 0.22;
        }
        let report = analyze_features(&[audio], &video, 0.0, 120.0, fps30());
        let primary = report.suggestion.expect("Expected highlight");
        assert!(
            primary.start <= 54.0,
            "Expected >= 3 s calm buildup before 57 s opening action: {primary:?}"
        );
    }

    #[test]
    fn secondary_mic_track_does_not_mask_primary_yamnet_or_fabricate_silent_combat() {
        let n = 1200; // 120 s
        let mut game_audio = calm_audio(n);
        for b in &mut game_audio {
            b.rms_db = -33.0;
        }
        let mut mic_audio = calm_audio(n);
        for b in &mut mic_audio {
            b.rms_db = -60.0;
        }
        let mut video = calm_video(n);
        // 30..35 s: loud casual mic chatter (-10 dB) while game audio is quiet (-33 dB),
        // with some camera movement. Must NOT outrank a real quieter-game tactical gunfight.
        for i in 300..350 {
            mic_audio[i].rms_db = -10.0;
            mic_audio[i].flux = 0.28;
            video[i].global_diff = 0.14;
            video[i].local_action = 0.16;
        }
        // 85..91 s: real tactical FPS gunfight on quieter game audio (-22 dB, well below
        // mic peak -10 dB but above game p95) with steady crosshair (live video, low pan)
        // and strong YAMNet combat + mic reaction.
        for i in 850..910 {
            game_audio[i].rms_db = -22.0;
            game_audio[i].flux = 0.24;
            video[i].global_diff = 0.05;
            video[i].local_action = 0.05;
        }
        for b in &mut mic_audio[900..930] {
            b.rms_db = -12.0;
            b.flux = 0.24;
        }
        let mut ym = crate::yamnet::YamnetTimeline {
            combat_prob: vec![0.0; n],
            reaction_prob: vec![0.0; n],
            mundane_prob: vec![0.0; n],
        };
        for slot in &mut ym.combat_prob[850..910] {
            *slot = 0.92;
        }
        let report = analyze_features_full(
            &[game_audio, mic_audio],
            &video,
            None,
            None,
            Some(&ym),
            0.0,
            120.0,
            fps30(),
            false,
        );
        let primary = report
            .suggestion
            .expect("Expected real tactical fight highlight");
        assert!(
            primary.start >= 75.0 && primary.end >= 90.0,
            "Real game gunfight with YAMNet should beat mic chatter over silent game audio: {primary:?}"
        );
    }
}
