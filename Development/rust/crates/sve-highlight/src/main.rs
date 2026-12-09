//! Standalone highlight-analysis evaluator for Phase 1 prototyping and real-recording
//! verification. Reads recordings strictly read-only and never modifies source files.

use editor_core::SourceId;
use media_engine::{HighlightOptions, HighlightReport, Tools, uncancelled};
use serde::Serialize;
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::ExitCode,
};

#[derive(Serialize)]
struct EvaluatedRecording {
    label: String,
    duration_seconds: f64,
    width: u32,
    height: u32,
    fps: f64,
    hdr: bool,
    audio_streams: usize,
    report: HighlightReport,
}

fn is_media_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "mp4" | "mkv" | "mov" | "webm" | "avi" | "m4v"
            )
        })
}

fn collect_inputs(paths: &[PathBuf]) -> media_engine::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for path in paths {
        if path.is_dir() {
            let mut entries: Vec<PathBuf> = fs::read_dir(path)?
                .filter_map(|e| e.ok().map(|entry| entry.path()))
                .filter(|p| p.is_file() && is_media_file(p))
                .collect();
            entries.sort();
            files.extend(entries);
        } else {
            files.push(path.clone());
        }
    }
    Ok(files)
}

fn format_mmss(seconds: f64) -> String {
    let total_ms = (seconds.max(0.0) * 1000.0).round() as u64;
    let mins = total_ms / 60_000;
    let secs = (total_ms % 60_000) as f64 / 1000.0;
    format!("{mins:02}:{secs:05.2}")
}

fn discover_tools(cache: PathBuf) -> media_engine::Result<Tools> {
    if let Ok(tools) = Tools::discover(cache.clone()) {
        return Ok(tools);
    }
    let cwd = env::current_dir()?;
    for root in cwd.ancestors() {
        let ff = root.join("Development/vendor/ffmpeg");
        let mpv = root.join("Development/vendor/mpv/libmpv-2.dll");
        if ff.join("ffmpeg.exe").is_file() && ff.join("ffprobe.exe").is_file() && mpv.is_file() {
            return Ok(Tools {
                ffmpeg: ff.join("ffmpeg.exe"),
                ffprobe: ff.join("ffprobe.exe"),
                mpv,
                cache,
                tone_mapping: media_engine::SdrToneMapping::Auto,
            });
        }
    }
    Err("Could not locate bundled FFmpeg tools. Run setup.ps1 first.".into())
}

fn run() -> media_engine::Result<()> {
    let mut args = env::args_os().skip(1);
    let mut inputs = Vec::new();
    let mut json_out: Option<PathBuf> = None;
    let mut low_priority = false;
    let mut instant_replay = false;
    let mut range_start = 0.0_f64;
    let mut range_end: Option<f64> = None;

    while let Some(arg) = args.next() {
        let s = arg.to_string_lossy();
        match s.as_ref() {
            "--json-out" => {
                let target = args.next().ok_or("Missing path after --json-out")?;
                json_out = Some(PathBuf::from(target));
            }
            "--low-priority" => low_priority = true,
            "--instant-replay" => instant_replay = true,
            "--start" => {
                let v = args.next().ok_or("Missing seconds after --start")?;
                range_start = v.to_string_lossy().parse()?;
            }
            "--end" => {
                let v = args.next().ok_or("Missing seconds after --end")?;
                range_end = Some(v.to_string_lossy().parse()?);
            }
            "--help" | "-h" => {
                println!(
                    "Usage: sve-highlight [--low-priority] [--instant-replay] [--start <sec>] [--end <sec>] [--json-out <file>] <recording-or-dir>..."
                );
                return Ok(());
            }
            _ => inputs.push(PathBuf::from(arg)),
        }
    }

    if inputs.is_empty() {
        return Err(
            "Usage: sve-highlight [--low-priority] [--instant-replay] [--start <sec>] [--end <sec>] [--json-out <file>] <recording-or-dir>..."
                .into(),
        );
    }

    let files = collect_inputs(&inputs)?;
    if files.is_empty() {
        return Err("No supported media files found in the given paths".into());
    }

    let cache = env::temp_dir().join("sve-highlight-cache");
    let tools = discover_tools(cache)?;
    let cancel = uncancelled();

    let mut results = Vec::with_capacity(files.len());
    for (idx, file) in files.iter().enumerate() {
        let abs = std::path::absolute(file).unwrap_or_else(|_| file.clone());
        let label = abs
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| format!("recording-{idx}"));
        let source = match tools.probe(&abs, SourceId((idx + 1) as u64), &cancel) {
            Ok(s) => s,
            Err(err) => {
                eprintln!("[ERROR] {label}: probe failed: {err}");
                continue;
            }
        };
        let options = HighlightOptions {
            range_start,
            range_end,
            audio_stream: 0,
            low_priority,
            instant_replay,
        };
        let report = match tools.suggest_highlight(&source, options, &cancel) {
            Ok(r) => r,
            Err(err) => {
                eprintln!("[ERROR] {label}: analysis failed: {err}");
                continue;
            }
        };

        let total_ms = report.audio_extract_ms + report.video_extract_ms + report.scoring_ms;
        if let Some(s) = &report.suggestion {
            let kept = s.end - s.start;
            let pct = (kept / source.duration.max(0.001)) * 100.0;
            println!(
                "[SUGGEST] {label} ({:.1}s, {}x{}@{:.0}fps, {}a{}, {} highlights) -> {}..{} ({:.1}s, {:.0}%) | core {}..{} | score={:.2} prom={:.2} aud={:.2} vid={:.2} voc={:.2} | speech_edge=({:.2},{:.2}) | {}ms (a:{} v:{} s:{})",
                source.duration,
                source.width,
                source.height,
                source.rate.fps(),
                source.audio.len(),
                if source.hdr() { ", HDR" } else { "" },
                report.suggestions.len(),
                format_mmss(s.start),
                format_mmss(s.end),
                kept,
                pct,
                format_mmss(s.core_start),
                format_mmss(s.core_end),
                s.score,
                s.prominence,
                s.audio_evidence,
                s.video_evidence,
                s.vocal_evidence,
                s.start_speech_level,
                s.end_speech_level,
                total_ms,
                report.audio_extract_ms,
                report.video_extract_ms,
                report.scoring_ms,
            );
            for (i, item) in report.suggestions.iter().enumerate() {
                let marker =
                    if (item.start - s.start).abs() < 1e-3 && (item.end - s.end).abs() < 1e-3 {
                        "*"
                    } else {
                        " "
                    };
                println!(
                    "  [{marker}{}] {}..{} ({:.1}s) | core {}..{} | score={:.2} prom={:.2} aud={:.2} vid={:.2} voc={:.2}",
                    i + 1,
                    format_mmss(item.start),
                    format_mmss(item.end),
                    item.end - item.start,
                    format_mmss(item.core_start),
                    format_mmss(item.core_end),
                    item.score,
                    item.prominence,
                    item.audio_evidence,
                    item.video_evidence,
                    item.vocal_evidence,
                );
            }
        } else {
            println!(
                "[ABSTAIN] {label} ({:.1}s, {}x{}@{:.0}fps, {}a{}) -> {} (candidates={}) | {}ms (a:{} v:{} s:{})",
                source.duration,
                source.width,
                source.height,
                source.rate.fps(),
                source.audio.len(),
                if source.hdr() { ", HDR" } else { "" },
                report.reason,
                report.candidates_considered,
                total_ms,
                report.audio_extract_ms,
                report.video_extract_ms,
                report.scoring_ms,
            );
        }

        results.push(EvaluatedRecording {
            label,
            duration_seconds: source.duration,
            width: source.width,
            height: source.height,
            fps: source.rate.fps(),
            hdr: source.hdr(),
            audio_streams: source.audio.len(),
            report,
        });
    }

    if let Some(out_path) = json_out {
        if let Some(parent) = out_path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }
        fs::write(out_path, serde_json::to_string_pretty(&results)?)?;
    }

    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}
