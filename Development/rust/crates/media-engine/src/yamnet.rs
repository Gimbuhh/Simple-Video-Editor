//! Layer 2 highlight audio ML: local YAMNet (Apache-2.0, 521 AudioSet classes)
//! executed via ONNX Runtime (`platform_windows::OrtSession`) over the 16 kHz
//! mono PCM waveform already extracted for highlight analysis.

use super::Result;
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

const YAMNET_CLASSES: usize = 521;
const YAMNET_HOP_SECONDS: f64 = 0.48;
const YAMNET_WINDOW_SECONDS: f64 = 0.96;
const YAMNET_SAMPLE_RATE: usize = 16_000;
const YAMNET_CHUNK_SAMPLES: usize = 180 * YAMNET_SAMPLE_RATE; // 3 min per chunk
const BIN_SECONDS: f64 = 0.1;

/// Official AudioSet class indices for high-precision combat / explosive cues.
const COMBAT_CLASSES: &[usize] = &[
    420, // Explosion
    421, // Gunshot, gunfire
    422, // Machine gun
    423, // Fusillade
    424, // Artillery fire
    425, // Cap gun
    430, // Boom
    437, // Shatter
    463, // Smash, crash
];

/// Official AudioSet class indices for human vocal excitement / laughter / hype.
const REACTION_CLASSES: &[usize] = &[
    6,  // Shout
    8,  // Whoop
    9,  // Yell
    10, // Children shouting
    11, // Screaming
    13, // Laughter
    15, // Giggle
    16, // Snicker
    17, // Belly laugh
    18, // Chuckle, chortle
    39, // Gasp
    58, // Clapping
    61, // Cheering
    62, // Applause
];

/// Official AudioSet class indices for ambient / idle / non-highlight noise.
const MUNDANE_CLASSES: &[usize] = &[
    48,  // Walk, footsteps
    277, // Wind
    279, // Wind noise (microphone)
    378, // Typing
    380, // Computer keyboard
    481, // Rustle
    490, // Hum
    494, // Silence
    509, // Static
    510, // Mains hum
    514, // White noise
    515, // Pink noise
];

#[derive(Clone, Debug, Default)]
pub(crate) struct YamnetTimeline {
    /// Probability (`0..1`) of combat/gunfire/explosion/impact per 0.1 s bin.
    pub combat_prob: Vec<f32>,
    /// Probability (`0..1`) of human vocal reaction (laugh/shout/cheer/gasp) per 0.1 s bin.
    pub reaction_prob: Vec<f32>,
    /// Probability (`0..1`) of mundane ambient/silence/footsteps per 0.1 s bin.
    pub mundane_prob: Vec<f32>,
}

struct CachedYamnet {
    key: (PathBuf, PathBuf),
    session: platform_windows::OrtSession,
}

static YAMNET_CACHE: OnceLock<Mutex<Option<CachedYamnet>>> = OnceLock::new();

/// Locate bundled `onnxruntime.dll` and `yamnet.onnx` relative to `ffmpeg` (the
/// portable `App/bin` folder) or the local dev `.tools/ml` directory.
pub(crate) fn discover_yamnet_assets(ffmpeg: &Path) -> Option<(PathBuf, PathBuf)> {
    let mut candidates = Vec::new();
    if let Some(bin_dir) = ffmpeg.parent() {
        candidates.push((bin_dir.join("onnxruntime.dll"), bin_dir.join("yamnet.onnx")));
        if let Some(app_dir) = bin_dir.parent() {
            candidates.push((
                app_dir.join("bin/onnxruntime.dll"),
                app_dir.join("models/yamnet.onnx"),
            ));
        }
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(exe_dir) = exe.parent()
    {
        candidates.push((
            exe_dir.join("bin/onnxruntime.dll"),
            exe_dir.join("bin/yamnet.onnx"),
        ));
        for anc in exe_dir.ancestors().take(5) {
            candidates.push((
                anc.join("Development/vendor/ml/onnxruntime.dll"),
                anc.join("Development/vendor/ml/yamnet.onnx"),
            ));
            candidates.push((
                anc.join("Development/.tools/ml/ort/onnxruntime.dll"),
                anc.join("Development/.tools/ml/yamnet.onnx"),
            ));
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        for anc in cwd.ancestors().take(4) {
            candidates.push((
                anc.join("App/bin/onnxruntime.dll"),
                anc.join("App/bin/yamnet.onnx"),
            ));
            candidates.push((
                anc.join("Development/vendor/ml/onnxruntime.dll"),
                anc.join("Development/vendor/ml/yamnet.onnx"),
            ));
            candidates.push((
                anc.join("Development/.tools/ml/ort/onnxruntime.dll"),
                anc.join("Development/.tools/ml/yamnet.onnx"),
            ));
        }
    }

    for (dll, model) in candidates {
        if dll.is_file() && model.is_file() {
            let abs_dll = std::path::absolute(&dll).unwrap_or(dll);
            let abs_model = std::path::absolute(&model).unwrap_or(model);
            return Some((abs_dll, abs_model));
        }
    }
    None
}

/// Classify a 16 kHz mono PCM waveform (`-1.0..=1.0`) with YAMNet and project
/// semantic combat/reaction/mundane probabilities onto `total_bins` (10 Hz).
/// Returns `Ok(None)` gracefully if ONNX Runtime or `yamnet.onnx` is absent.
pub(crate) fn classify_audio_yamnet(
    ffmpeg: &Path,
    samples_16k: &[f32],
    total_bins: usize,
    low_priority: bool,
) -> Result<Option<YamnetTimeline>> {
    if samples_16k.len() < YAMNET_SAMPLE_RATE || total_bins == 0 {
        return Ok(None);
    }
    let Some((dll, model)) = discover_yamnet_assets(ffmpeg) else {
        return Ok(None);
    };

    let threads = if low_priority { 2 } else { 4 };
    let cache = YAMNET_CACHE.get_or_init(|| Mutex::new(None));
    let mut guard = cache.lock().map_err(|_| "YAMNet session mutex poisoned")?;

    let needs_load = guard
        .as_ref()
        .is_none_or(|cached| cached.key.0 != dll || cached.key.1 != model);
    if needs_load {
        verify_pinned_ml_assets(&dll, &model)?;
        let session = platform_windows::OrtSession::load(&dll, &model, threads)
            .map_err(|e| format!("Failed loading YAMNet ONNX session: {e}"))?;
        *guard = Some(CachedYamnet {
            key: (dll, model),
            session,
        });
    }
    let session = &mut guard.as_mut().unwrap().session;

    // Run in bounded chunks (3 min max per call) to keep peak RAM modest on
    // hour-long recordings while executing typical 3 min replays in one shot.
    let mut patch_scores: Vec<(f64, f32, f32, f32)> = Vec::new();
    let mut offset_samples = 0_usize;
    while offset_samples < samples_16k.len() {
        let end_samples = (offset_samples + YAMNET_CHUNK_SAMPLES).min(samples_16k.len());
        let chunk = &samples_16k[offset_samples..end_samples];
        if chunk.len() < YAMNET_SAMPLE_RATE / 2 {
            break;
        }
        let out = session
            .run_f32(chunk, &[chunk.len() as i64])
            .map_err(|e| format!("YAMNet inference failed: {e}"))?;
        if out.shape.len() != 2 || out.shape[1] != YAMNET_CLASSES {
            return Err(format!("Unexpected YAMNet output shape: {:?}", out.shape).into());
        }
        let chunk_start_sec = offset_samples as f64 / YAMNET_SAMPLE_RATE as f64;
        let num_patches = out.shape[0];
        for p in 0..num_patches {
            let row = &out.data[p * YAMNET_CLASSES..(p + 1) * YAMNET_CLASSES];
            let combat = noisy_or_thresholded(row, COMBAT_CLASSES, 0.08);
            let reaction = noisy_or_thresholded(row, REACTION_CLASSES, 0.10);
            let mundane = noisy_or_thresholded(row, MUNDANE_CLASSES, 0.10);
            let center_sec =
                chunk_start_sec + p as f64 * YAMNET_HOP_SECONDS + YAMNET_WINDOW_SECONDS * 0.5;
            patch_scores.push((center_sec, combat, reaction, mundane));
        }
        offset_samples = end_samples;
    }

    Ok(Some(project_yamnet_patches(&patch_scores, total_bins)))
}

fn verify_pinned_ml_assets(dll: &Path, model: &Path) -> Result<()> {
    let pins: serde_json::Value =
        serde_json::from_str(include_str!("../../../../scripts/dependencies.json"))?;
    let expected_dll = pins["OnnxRuntimeLibrarySha256"]
        .as_str()
        .ok_or("Missing OnnxRuntimeLibrarySha256 pin")?;
    let expected_model = pins["YamnetSha256"]
        .as_str()
        .ok_or("Missing YamnetSha256 pin")?;
    if !sha256_file(dll)?.eq_ignore_ascii_case(expected_dll) {
        return Err("onnxruntime.dll checksum does not match the pinned native bundle".into());
    }
    if !sha256_file(model)?.eq_ignore_ascii_case(expected_model) {
        return Err("yamnet.onnx checksum does not match the pinned native bundle".into());
    }
    Ok(())
}

fn sha256_file(path: &Path) -> Result<String> {
    let mut input = File::open(path)?;
    let mut hash = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let count = input.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        hash.update(&buffer[..count]);
    }
    Ok(format!("{:x}", hash.finalize()))
}

/// Combine class probabilities with Noisy-OR after subtracting a small noise
/// floor so weak 2-7% background leakage across multiple classes does not
/// saturate to 1.0 during ordinary gameplay.
fn noisy_or_thresholded(scores: &[f32], indices: &[usize], floor: f32) -> f32 {
    let scale = (1.0 - floor).max(0.01);
    let mut complement = 1.0_f32;
    for &idx in indices {
        if let Some(&raw) = scores.get(idx) {
            let p = ((raw.clamp(0.0, 1.0) - floor) / scale).max(0.0);
            complement *= 1.0 - p;
        }
    }
    (1.0 - complement).clamp(0.0, 1.0)
}

fn project_yamnet_patches(patches: &[(f64, f32, f32, f32)], total_bins: usize) -> YamnetTimeline {
    let mut combat_prob = vec![0.0_f32; total_bins];
    let mut reaction_prob = vec![0.0_f32; total_bins];
    let mut mundane_prob = vec![0.0_f32; total_bins];
    if patches.is_empty() || total_bins == 0 {
        return YamnetTimeline {
            combat_prob,
            reaction_prob,
            mundane_prob,
        };
    }

    let mut cursor = 0_usize;
    for i in 0..total_bins {
        let t = (i as f64 + 0.5) * BIN_SECONDS;
        while cursor + 1 < patches.len() && patches[cursor + 1].0 <= t {
            cursor += 1;
        }
        let p0 = patches[cursor];
        if cursor + 1 >= patches.len() || t <= p0.0 {
            combat_prob[i] = p0.1;
            reaction_prob[i] = p0.2;
            mundane_prob[i] = p0.3;
        } else {
            let p1 = patches[cursor + 1];
            let alpha = ((t - p0.0) / (p1.0 - p0.0).max(1e-6)).clamp(0.0, 1.0) as f32;
            let inv = 1.0 - alpha;
            combat_prob[i] = p0.1 * inv + p1.1 * alpha;
            reaction_prob[i] = p0.2 * inv + p1.2 * alpha;
            mundane_prob[i] = p0.3 * inv + p1.3 * alpha;
        }
    }

    YamnetTimeline {
        combat_prob,
        reaction_prob,
        mundane_prob,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noisy_or_combines_independent_audio_class_probabilities() {
        let mut row = vec![0.0_f32; YAMNET_CLASSES];
        row[421] = 0.6; // Gunshot
        row[420] = 0.5; // Explosion
        let p = noisy_or_thresholded(&row, COMBAT_CLASSES, 0.0);
        assert!(
            (p - 0.8).abs() < 1e-5,
            "Expected 1 - 0.4*0.5 = 0.8, got {p}"
        );

        // Weak sub-floor background noise across many classes must stay zero.
        let mut noisy = vec![0.0_f32; YAMNET_CLASSES];
        for &idx in COMBAT_CLASSES {
            noisy[idx] = 0.05;
        }
        assert_eq!(noisy_or_thresholded(&noisy, COMBAT_CLASSES, 0.08), 0.0);
    }

    #[test]
    fn projects_yamnet_patches_onto_10hz_timeline() {
        let patches = vec![(0.5, 0.2, 0.0, 0.7), (1.0, 0.8, 0.4, 0.1)];
        let tl = project_yamnet_patches(&patches, 15);
        assert!((tl.combat_prob[4] - 0.2).abs() < 0.05);
        assert!((tl.combat_prob[7] - 0.5).abs() < 0.12);
        assert!((tl.reaction_prob[10] - 0.4).abs() < 0.05);
    }
}
