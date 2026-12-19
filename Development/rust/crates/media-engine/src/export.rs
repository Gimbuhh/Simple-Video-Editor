use super::*;
use project_store::{Codec, unique_id};
#[derive(Clone, Debug)]
pub struct ExportProgress {
    pub fraction: f64,
    pub message: String,
}
#[derive(Clone, Debug)]
pub struct Segment {
    pub clip: Option<usize>,
    pub frames: u64,
    pub duration: f64,
    /// Frames at the start of the clip that play inside the preceding crossfade.
    pub head_frames: u64,
    /// Frames at the end of the clip that play inside the following crossfade.
    pub tail_frames: u64,
    /// A crossfade part between two touching clips (indices into the clips).
    pub transition: Option<Transition>,
}
/// A crossfade centered on the cut between `from` and `to`. The outgoing clip
/// supplies `before` frames ahead of the cut and the incoming one `after`
/// frames past it, so the timeline length and every position stay unchanged.
/// Frames needed beyond a trim come from the recording; where the recording
/// ends, its boundary frame is held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Transition {
    pub from: usize,
    pub to: usize,
    pub before: u64,
    pub after: u64,
}
pub fn segments(document: &SavedProject) -> Result<Vec<Segment>> {
    document.validate()?;
    if document.clips.is_empty() && document.metadata.audio_items.is_empty() {
        return Err("Add clips before exporting".into());
    }
    let fps = document.metadata.output.rate.fps();
    let segment = |clip, frames: u64| Segment {
        clip,
        frames,
        duration: frames as f64 / fps,
        head_frames: 0,
        tail_frames: 0,
        transition: None,
    };
    let mut frames = 0_u64;
    let mut result: Vec<Segment> = Vec::new();
    for (index, clip) in document.clips.iter().enumerate() {
        let start = (clip.timeline_start * fps).round_ties_even() as u64;
        if start > frames {
            let gap = start - frames;
            result.push(segment(None, gap));
            frames += gap;
        }
        let count = (clip.duration() * fps).round_ties_even().max(1.0) as u64;
        let crossfade =
            project_store::active_crossfade(&document.clips, &document.metadata.adjustments, index);
        let mut current = segment(Some(index), count);
        if crossfade > 0.0
            && let Some(previous) = result
                .last_mut()
                .filter(|s| s.clip == Some(index - 1) && s.transition.is_none())
        {
            // Keep at least one frame of each clip outside the crossfade.
            let length = ((crossfade * fps).round_ties_even() as u64)
                .min(previous.frames.saturating_sub(1) * 2)
                .min(count.saturating_sub(1) * 2);
            let before = length / 2;
            let after = length - before;
            if before > 0 && after > 0 {
                previous.frames -= before;
                previous.tail_frames = before;
                previous.duration = previous.frames as f64 / fps;
                current.frames -= after;
                current.head_frames = after;
                current.duration = current.frames as f64 / fps;
                let mut part = segment(None, length);
                part.transition = Some(Transition {
                    from: index - 1,
                    to: index,
                    before,
                    after,
                });
                result.push(part);
            }
        }
        result.push(current);
        frames = frames.checked_add(count).ok_or("Export is too long")?;
    }
    let end = document
        .metadata
        .duration(&editor_core::Timeline::new(document.clips.clone())?);
    let end_frames = (end * fps).round_ties_even() as u64;
    if end_frames > frames {
        result.push(segment(None, end_frames - frames));
    }
    Ok(result)
}
/// Where a crossfade sits on the timeline, in seconds, as export renders it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TransitionWindow {
    pub transition: Transition,
    pub start: f64,
    pub duration: f64,
    pub frames: u64,
}
pub fn transition_windows(document: &SavedProject) -> Result<Vec<TransitionWindow>> {
    if !document
        .metadata
        .adjustments
        .values()
        .any(|a| a.crossfade_in > 0.0)
    {
        return Ok(Vec::new());
    }
    let fps = document.metadata.output.rate.fps();
    let mut frames = 0_u64;
    let mut windows = Vec::new();
    for part in segments(document)? {
        if let Some(transition) = part.transition {
            windows.push(TransitionWindow {
                transition,
                start: frames as f64 / fps,
                duration: part.duration,
                frames: part.frames,
            });
        }
        frames += part.frames;
    }
    Ok(windows)
}
/// Size of crossfade preview renders: the export aspect, at most 1280x720.
pub fn transition_preview_output(output: &OutputSettings) -> OutputSettings {
    let scale = (1280.0 / f64::from(output.width))
        .min(720.0 / f64::from(output.height))
        .min(1.0);
    let even = |value: u32| ((f64::from(value) * scale / 2.0).round() as u32).max(1) * 2;
    OutputSettings {
        width: even(output.width),
        height: even(output.height),
        rate: output.rate,
        profile: ColorProfile::Sdr,
        codec: Codec::H264,
        quality: 20,
        gpu: false,
    }
}
impl Tools {
    /// Render (or reuse) a short SDR preview of one crossfade with the same
    /// graph export uses. Every frame is a keyframe so seeks and frame steps
    /// inside it are exact. The file lives in the generated preview cache.
    pub fn transition_preview(
        &self,
        document: &SavedProject,
        window: &TransitionWindow,
        cancel: &Cancel,
    ) -> Result<MediaSource> {
        let mut preview = document.clone();
        preview.metadata.output = transition_preview_output(&document.metadata.output);
        let output = preview.metadata.output.clone();
        let transition = window.transition;
        let mut identity = String::from("transition-v1");
        for index in [transition.from, transition.to] {
            let clip = &document.clips[index];
            let source = document
                .metadata
                .sources
                .iter()
                .find(|s| s.id == clip.source)
                .ok_or("Missing source")?;
            identity.push_str(&format!(
                "|{}|{:?}|{:?}|{:?}|{:?}",
                self.cache_key(source)?,
                document.metadata.interpretations.get(&clip.source),
                (clip.source_in, clip.source_out),
                document.metadata.adjustments.get(&clip.id),
                source.audio
            ));
        }
        identity.push_str(&format!("|{output:?}|{transition:?}|{}", window.frames));
        let key = format!("{:x}", Sha256::digest(identity.as_bytes()));
        let path = self
            .cache_directory("transitions")?
            .join(format!("{key}.mkv"));
        let source = MediaSource {
            id: SourceId(u64::MAX - 1),
            path: path.to_string_lossy().into_owned(),
            duration: window.duration,
            width: output.width,
            height: output.height,
            display_width: f64::from(output.width),
            display_height: f64::from(output.height),
            rotation: 0.0,
            sample_aspect_ratio: 1.0,
            rate: output.rate,
            codec: "h264".into(),
            video_stream: 0,
            audio: vec![project_store::AudioStream {
                index: 1,
                label: "Crossfade".into(),
                channels: 2,
            }],
            transfer: "bt709".into(),
            primaries: "bt709".into(),
            matrix: "bt709".into(),
            range: "tv".into(),
            pixel_format: "yuv420p".into(),
            chroma_location: String::new(),
        };
        if path.is_file() {
            return Ok(source);
        }
        let fps = output.rate.fps();
        let segment = Segment {
            clip: None,
            frames: window.frames,
            duration: window.frames as f64 / fps,
            head_frames: 0,
            tail_frames: 0,
            transition: Some(transition),
        };
        let mut args = ["-hide_banner", "-loglevel", "error", "-nostdin", "-y"]
            .map(str::to_owned)
            .to_vec();
        self.transition_arguments(&preview, &segment, transition, &mut args)?;
        args.extend(
            [
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-crf",
                "20",
                "-g",
                "1",
                "-pix_fmt",
                "yuv420p",
                "-color_primaries",
                "bt709",
                "-color_trc",
                "bt709",
                "-colorspace",
                "bt709",
                "-color_range",
                "tv",
                "-c:a",
                "pcm_s16le",
                "-ar",
                "48000",
                "-ac",
                "2",
                "-f",
                "matroska",
            ]
            .map(str::to_owned),
        );
        let temporary = path.with_extension(format!("{}.tmp", unique_id()));
        args.push(temporary.to_string_lossy().into_owned());
        let result = run(&self.ffmpeg, &args, cancel, |_| {})
            .and_then(|_| check_cancel(cancel))
            .and_then(|()| Ok(platform_windows::replace_file(&temporary, &path)?));
        if result.is_err() {
            let _ = std::fs::remove_file(&temporary);
        }
        result.map(|()| source)
    }
}
/// Video fade filters for one clip part, relative to the part's first frame.
/// A crossfade replaces the fade on the side where it sits.
pub fn video_fade_filters(adjustment: &ClipSettings, segment: &Segment) -> String {
    let mut filters = String::new();
    if adjustment.video_fade_in > 0.0 && segment.head_frames == 0 {
        filters.push_str(&format!(
            ",fade=t=in:st=0:d={:.6}",
            adjustment.video_fade_in.min(segment.duration)
        ));
    }
    if adjustment.video_fade_out > 0.0 && segment.tail_frames == 0 {
        let fade = adjustment.video_fade_out.min(segment.duration);
        filters.push_str(&format!(
            ",fade=t=out:st={:.6}:d={fade:.6}",
            segment.duration - fade
        ));
    }
    filters
}
pub fn encoder_arguments(output: &OutputSettings) -> Result<Vec<String>> {
    if output.profile == ColorProfile::Hdr10 && output.codec == Codec::H264 {
        return Err("HDR10 requires AV1 or HEVC".into());
    }
    let quality = output.quality.to_string();
    let codec = match (output.codec, output.gpu) {
        (Codec::Av1, true) => "av1_nvenc",
        (Codec::H264, true) => "h264_nvenc",
        (Codec::Hevc, true) => "hevc_nvenc",
        (Codec::Av1, false) => "libsvtav1",
        (Codec::H264, false) => "libx264",
        (Codec::Hevc, false) => "libx265",
    };
    let mut result = vec!["-c:v".into(), codec.into()];
    if output.gpu {
        result.extend(
            [
                "-preset", "p6", "-tune", "hq", "-rc", "vbr", "-cq", &quality, "-b:v", "0",
            ]
            .map(str::to_owned),
        );
    } else {
        result.extend(
            [
                "-preset",
                if output.codec == Codec::Av1 {
                    "8"
                } else {
                    "medium"
                },
                "-crf",
                &quality,
            ]
            .map(str::to_owned),
        );
        if output.codec == Codec::Av1 {
            result.extend(["-svtav1-params", "lp=4"].map(str::to_owned));
        }
        if output.codec == Codec::Hevc {
            result.extend(["-x265-params", "pools=4:log-level=error"].map(str::to_owned));
        }
    }
    result.extend([
        "-pix_fmt".into(),
        if output.profile == ColorProfile::Hdr10 {
            if output.gpu { "p010le" } else { "yuv420p10le" }
        } else {
            "yuv420p"
        }
        .into(),
    ]);
    Ok(result)
}
impl Tools {
    pub fn supports_gpu(&self, output: &OutputSettings, cancel: &Cancel) -> Result<bool> {
        check_cancel(cancel)?;
        let mut args = [
            "-v",
            "error",
            "-nostdin",
            "-f",
            "lavfi",
            "-i",
            "color=s=256x144:r=30:d=0.1",
            "-frames:v",
            "1",
        ]
        .map(str::to_owned)
        .to_vec();
        args.extend(encoder_arguments(output)?);
        args.extend(["-f", "null", "-"].map(str::to_owned));
        let supported = run(&self.ffmpeg, &args, cancel, |_| {}).is_ok();
        check_cancel(cancel)?;
        Ok(supported)
    }
    pub fn export_adaptive(
        &self,
        document: &SavedProject,
        destination: &Path,
        cancel: &Cancel,
        mut progress: impl FnMut(ExportProgress),
    ) -> Result<bool> {
        let mut snapshot = document.clone();
        if snapshot.metadata.output.gpu && !self.supports_gpu(&snapshot.metadata.output, cancel)? {
            snapshot.metadata.output.gpu = false;
            progress(ExportProgress {
                fraction: 0.0,
                message: "NVIDIA encoding is unavailable · using the CPU encoder".into(),
            });
        }
        self.export(&snapshot, destination, cancel, progress)?;
        Ok(snapshot.metadata.output.gpu)
    }
    pub fn export(
        &self,
        document: &SavedProject,
        destination: &Path,
        cancel: &Cancel,
        mut progress: impl FnMut(ExportProgress),
    ) -> Result<()> {
        let planned = segments(document)?;
        let output = &document.metadata.output;
        let destination = if destination.is_absolute() {
            destination.to_path_buf()
        } else {
            std::env::current_dir()?.join(destination)
        };
        for source in &document.metadata.sources {
            let authorized = media_path::RecordingPath::authorize(Path::new(&source.path))?;
            if platform_windows::ordinal_ignore_case(
                &destination.to_string_lossy(),
                &authorized.as_path().to_string_lossy(),
            ) || destination.exists()
                && platform_windows::same_file(&destination, authorized.as_path())?
            {
                return Err("Choose an output different from every source recording".into());
            }
        }
        let total: f64 = planned.iter().map(|s| s.duration).sum();
        let parent = destination.parent().ok_or("Invalid destination")?;
        std::fs::create_dir_all(parent)?;
        let work = parent.join(format!(".sve-export-{}", unique_id()));
        std::fs::create_dir(&work)?;
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                for attempt in 0..5 {
                    if std::fs::remove_dir_all(&self.0).is_ok() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(100 * (attempt + 1)));
                }
            }
        }
        let _cleanup = Cleanup(work.clone());
        let mut completed = 0.0;
        for (index, segment) in planned.iter().enumerate() {
            check_cancel(cancel)?;
            let mut args = ["-hide_banner", "-loglevel", "error", "-nostdin", "-y"]
                .map(str::to_owned)
                .to_vec();
            if let Some(transition) = segment.transition {
                self.transition_arguments(document, segment, transition, &mut args)?;
            } else {
                let (source, adjustment) = if let Some(position) = segment.clip {
                    let clip = &document.clips[position];
                    let source = document
                        .metadata
                        .sources
                        .iter()
                        .find(|s| s.id == clip.source)
                        .ok_or("Missing source")?
                        .interpreted(
                            document
                                .metadata
                                .interpretations
                                .get(&clip.source)
                                .copied()
                                .unwrap_or_default(),
                        );
                    let path = media_path::RecordingPath::authorize(Path::new(&source.path))?;
                    let head = segment.head_frames as f64 / output.rate.fps();
                    args.extend([
                        "-ss".into(),
                        format!("{:.9}", clip.source_in + head),
                        "-noautorotate".into(),
                        "-i".into(),
                        path.as_path().to_string_lossy().into_owned(),
                    ]);
                    (
                        source,
                        document
                            .metadata
                            .adjustments
                            .get(&clip.id)
                            .cloned()
                            .unwrap_or_default(),
                    )
                } else {
                    args.extend([
                        "-f".into(),
                        "lavfi".into(),
                        "-i".into(),
                        format!(
                            "color=c=black:s={}x{}:r={}",
                            output.width,
                            output.height,
                            output.rate.rational()
                        ),
                    ]);
                    (
                        MediaSource {
                            id: SourceId(0),
                            path: String::new(),
                            duration: segment.duration,
                            width: output.width,
                            height: output.height,
                            display_width: f64::from(output.width),
                            display_height: f64::from(output.height),
                            rotation: 0.0,
                            sample_aspect_ratio: 1.0,
                            rate: output.rate,
                            codec: "rawvideo".into(),
                            video_stream: 0,
                            audio: Vec::new(),
                            transfer: "bt709".into(),
                            primaries: "bt709".into(),
                            matrix: "bt709".into(),
                            range: "tv".into(),
                            pixel_format: "yuv420p".into(),
                            chroma_location: String::new(),
                        },
                        ClipSettings::default(),
                    )
                };
                let audio = adjustment
                    .stream
                    .or_else(|| source.audio.first().map(|s| s.index));
                if audio.is_none() {
                    args.extend(
                        ["-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo"].map(str::to_owned),
                    );
                }
                let mut af = format!(
                    "aresample=48000:async=1:first_pts=0,apad,atrim=duration={:.9},asetpts=PTS-STARTPTS,volume={}dB",
                    segment.duration,
                    if adjustment.muted || adjustment.audio_separated {
                        -120.0
                    } else {
                        adjustment.gain_db
                    }
                );
                // A crossfade carries the sound across the cut on its side.
                if adjustment.fade_in > 0.0 && segment.head_frames == 0 {
                    af.push_str(&format!(
                        ",afade=t=in:st=0:d={}",
                        adjustment.fade_in.min(segment.duration)
                    ));
                }
                if adjustment.fade_out > 0.0 && segment.tail_frames == 0 {
                    let fade = adjustment.fade_out.min(segment.duration);
                    af.push_str(&format!(
                        ",afade=t=out:st={}:d={fade}",
                        segment.duration - fade
                    ));
                }
                let mut vf = self.video_filters(&source, &adjustment, output, true);
                let fades = video_fade_filters(&adjustment, segment);
                if !fades.is_empty() {
                    vf.push_str(",setpts=PTS-STARTPTS");
                    vf.push_str(&fades);
                }
                args.extend([
                    "-map".into(),
                    format!("0:{}", source.video_stream),
                    "-map".into(),
                    audio.map(|i| format!("0:{i}")).unwrap_or("1:a:0".into()),
                    "-t".into(),
                    format!("{:.9}", segment.duration),
                    "-frames:v".into(),
                    segment.frames.to_string(),
                    "-vf".into(),
                    vf,
                    "-af".into(),
                    af,
                ]);
            }
            args.extend(encoder_arguments(output)?);
            let hdr = output.profile == ColorProfile::Hdr10;
            args.extend(
                [
                    "-map_metadata",
                    "-1",
                    "-color_primaries",
                    if hdr { "bt2020" } else { "bt709" },
                    "-color_trc",
                    if hdr { "smpte2084" } else { "bt709" },
                    "-colorspace",
                    if hdr { "bt2020nc" } else { "bt709" },
                    "-color_range",
                    "tv",
                    "-c:a",
                    "pcm_s16le",
                    "-ar",
                    "48000",
                    "-ac",
                    "2",
                    "-progress",
                    "pipe:1",
                    "-nostats",
                ]
                .map(str::to_owned),
            );
            args.push(
                work.join(format!("part-{index:05}.mkv"))
                    .to_string_lossy()
                    .into_owned(),
            );
            let message = format!(
                "Encoding section {} of {}{}",
                index + 1,
                planned.len(),
                if segment.transition.is_some() {
                    " · crossfade"
                } else if segment.clip.is_none() {
                    " · empty timeline gap"
                } else {
                    ""
                }
            );
            run(&self.ffmpeg, &args, cancel, |line| {
                if let Some(value) = line
                    .strip_prefix("out_time_us=")
                    .and_then(|v| v.parse::<f64>().ok())
                {
                    progress(ExportProgress {
                        fraction: ((completed + (value / 1e6).min(segment.duration)) / total
                            * 0.92)
                            .clamp(0.0, 0.92),
                        message: message.clone(),
                    });
                }
            })?;
            completed += segment.duration;
        }
        let list = work.join("join.ffconcat");
        let mut file = std::fs::File::create(&list)?;
        writeln!(file, "ffconcat version 1.0")?;
        for (index, segment) in planned.iter().enumerate() {
            writeln!(
                file,
                "file 'part-{index:05}.mkv'\nduration {:.9}",
                segment.duration
            )?;
        }
        drop(file);
        let temporary = work.join("output.mp4");
        let mut args = [
            "-hide_banner",
            "-loglevel",
            "error",
            "-nostdin",
            "-y",
            "-f",
            "concat",
            "-safe",
            "1",
            "-i",
        ]
        .map(str::to_owned)
        .to_vec();
        args.push(list.to_string_lossy().into_owned());
        if !document.metadata.audio_items.is_empty() {
            let audio = self.detached_audio(document, &work, total, cancel)?;
            args.extend([
                "-f".into(),
                "concat".into(),
                "-safe".into(),
                "1".into(),
                "-i".into(),
                audio.to_string_lossy().into_owned(),
            ]);
            args.extend(["-filter_complex".into(), "[0:a:0][1:a:0]amix=inputs=2:duration=first:normalize=0,aresample=48000:async=1:first_pts=0[a]".into()]);
        }
        let independent_audio = !document.metadata.audio_items.is_empty();
        args.extend(
            [
                "-map",
                "0:v:0",
                "-map",
                if independent_audio { "[a]" } else { "0:a:0" },
                "-c:v",
                "copy",
                "-c:a",
                "aac",
                "-b:a",
                "192k",
                "-movflags",
                "+faststart",
                "-progress",
                "pipe:1",
                "-nostats",
            ]
            .map(str::to_owned),
        );
        if !independent_audio {
            args.extend(["-af", "aresample=48000:async=1:first_pts=0"].map(str::to_owned));
        }
        if output.codec == Codec::Hevc {
            args.extend(["-tag:v", "hvc1"].map(str::to_owned));
        }
        args.push(temporary.to_string_lossy().into_owned());
        progress(ExportProgress {
            fraction: 0.93,
            message: "Combining sections and finishing audio".into(),
        });
        run(&self.ffmpeg, &args, cancel, |_| {})?;
        let bytes = run(
            &self.ffprobe,
            &[
                "-v",
                "error",
                "-show_streams",
                "-show_format",
                "-of",
                "json",
            ]
            .map(str::to_owned)
            .into_iter()
            .chain([temporary.to_string_lossy().into_owned()])
            .collect::<Vec<_>>(),
            cancel,
            |_| {},
        )?;
        let verified = parse_probe(
            &bytes,
            temporary.to_string_lossy().into_owned(),
            SourceId(0),
        )?;
        if (verified.duration - total).abs() > 0.2_f64.max(document.clips.len() as f64 * 0.04) {
            return Err("Encoded duration does not match the edited sequence".into());
        }
        if output.profile == ColorProfile::Hdr10
            && (!verified.pixel_format.contains("10")
                || verified.transfer != "smpte2084"
                || verified.primaries != "bt2020"
                || verified.matrix != "bt2020nc")
        {
            return Err("HDR export failed pixel-format or color verification".into());
        }
        run(
            &self.ffmpeg,
            &["-v", "error", "-i"]
                .map(str::to_owned)
                .into_iter()
                .chain([temporary.to_string_lossy().into_owned()])
                .chain(["-f", "null", "-"].map(str::to_owned))
                .collect::<Vec<_>>(),
            cancel,
            |_| {},
        )?;
        check_cancel(cancel)?;
        platform_windows::replace_file(&temporary, &destination)?;
        progress(ExportProgress {
            fraction: 1.0,
            message: "Export complete".into(),
        });
        Ok(())
    }

    /// Inputs, graph and mapping for one crossfade part. Both sides pass
    /// through the same per-clip color/framing graph as ordinary parts, so the
    /// blend sees identical sizes, rates and pixel formats.
    fn transition_arguments(
        &self,
        document: &SavedProject,
        segment: &Segment,
        transition: Transition,
        args: &mut Vec<String>,
    ) -> Result<()> {
        let output = &document.metadata.output;
        let fps = output.rate.fps();
        let length = segment.duration;
        let before = transition.before as f64 / fps;
        let sides = [
            (
                transition.from,
                document.clips[transition.from].source_out - before,
            ),
            (
                transition.to,
                document.clips[transition.to].source_in - before,
            ),
        ];
        let mut graph = Vec::new();
        let mut silent_inputs = Vec::new();
        for (side, (position, wanted_start)) in sides.into_iter().enumerate() {
            let clip = &document.clips[position];
            let source = document
                .metadata
                .sources
                .iter()
                .find(|s| s.id == clip.source)
                .ok_or("Missing source")?
                .interpreted(
                    document
                        .metadata
                        .interpretations
                        .get(&clip.source)
                        .copied()
                        .unwrap_or_default(),
                );
            let adjustment = document
                .metadata
                .adjustments
                .get(&clip.id)
                .cloned()
                .unwrap_or_default();
            let path = media_path::RecordingPath::authorize(Path::new(&source.path))?;
            // Hold the first frame where the recording starts after the wanted
            // start; tpad's clone at the end does the same past its last frame.
            let start = wanted_start.max(0.0);
            let lead = start - wanted_start;
            args.extend([
                "-ss".into(),
                format!("{start:.9}"),
                "-t".into(),
                format!("{:.9}", length - lead + 1.0),
                "-noautorotate".into(),
                "-i".into(),
                path.as_path().to_string_lossy().into_owned(),
            ]);
            let mut video = format!(
                "[{side}:{}]{},setpts=PTS-STARTPTS",
                source.video_stream,
                self.video_filters(&source, &adjustment, output, true)
            );
            if lead > 0.0 {
                video.push_str(&format!(",tpad=start_mode=clone:start_duration={lead:.9}"));
            }
            video.push_str(&format!(
                ",tpad=stop_mode=clone:stop_duration={length:.9},trim=end_frame={},setpts=PTS-STARTPTS[v{side}]",
                segment.frames
            ));
            graph.push(video);
            let stream = adjustment
                .stream
                .or_else(|| source.audio.first().map(|s| s.index));
            let gain = if adjustment.muted || adjustment.audio_separated {
                -120.0
            } else {
                adjustment.gain_db
            };
            let fade = if side == 0 { "out" } else { "in" };
            match stream {
                Some(stream) => {
                    let delay = if lead > 0.0 {
                        format!(",adelay=delays={}:all=1", (lead * 1000.0).round() as u64)
                    } else {
                        String::new()
                    };
                    graph.push(format!(
                        "[{side}:{stream}]aresample=48000:async=1:first_pts=0{delay},apad,atrim=duration={length:.9},asetpts=PTS-STARTPTS,volume={gain}dB,afade=t={fade}:st=0:d={length:.9}[a{side}]"
                    ));
                }
                None => silent_inputs.push(side),
            }
        }
        for (offset, side) in silent_inputs.into_iter().enumerate() {
            args.extend(["-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo"].map(str::to_owned));
            graph.push(format!(
                "[{}:a:0]atrim=duration={length:.9},asetpts=PTS-STARTPTS[a{side}]",
                2 + offset
            ));
        }
        graph.push(format!(
            "[v0][v1]xfade=transition=fade:duration={length:.9}:offset=0,trim=end_frame={}[v]",
            segment.frames
        ));
        graph.push(format!(
            "[a0][a1]amix=inputs=2:duration=longest:normalize=0,atrim=duration={length:.9}[a]"
        ));
        args.extend([
            "-filter_complex".into(),
            graph.join(";"),
            "-map".into(),
            "[v]".into(),
            "-map".into(),
            "[a]".into(),
            "-t".into(),
            format!("{length:.9}"),
            "-frames:v".into(),
            segment.frames.to_string(),
        ]);
        Ok(())
    }

    // Render a single independent lane in bounded jobs, avoiding one enormous
    // command line / decoder per audio item. Silence preserves original gaps.
    fn detached_audio(
        &self,
        document: &SavedProject,
        work: &Path,
        total: f64,
        cancel: &Cancel,
    ) -> Result<PathBuf> {
        let list = work.join("audio.ffconcat");
        let mut file = std::fs::File::create(&list)?;
        writeln!(file, "ffconcat version 1.0")?;
        let mut cursor = 0.0;
        let mut part = 0;
        let mut render = |item: Option<&project_store::AudioItem>, duration: f64| -> Result<()> {
            check_cancel(cancel)?;
            if duration <= 0.000001 {
                return Ok(());
            }
            let mut args = ["-hide_banner", "-loglevel", "error", "-nostdin", "-y"]
                .map(str::to_owned)
                .to_vec();
            let mut af = format!(
                "aresample=48000:async=1:first_pts=0,apad,atrim=duration={duration:.9},asetpts=PTS-STARTPTS"
            );
            if let Some(item) = item {
                let source = document
                    .metadata
                    .sources
                    .iter()
                    .find(|s| s.id == item.clip.source)
                    .ok_or("Unknown audio recording")?;
                let path = media_path::RecordingPath::authorize(Path::new(&source.path))?;
                let stream = item
                    .settings
                    .stream
                    .or_else(|| source.audio.first().map(|a| a.index))
                    .ok_or("Audio stream is missing")?;
                args.extend([
                    "-ss".into(),
                    format!("{:.9}", item.clip.source_in),
                    "-i".into(),
                    path.as_path().to_string_lossy().into_owned(),
                    "-map".into(),
                    format!("0:{stream}"),
                ]);
                af.push_str(&format!(
                    ",volume={}dB",
                    if item.settings.muted {
                        -120.0
                    } else {
                        item.settings.gain_db
                    }
                ));
                if item.settings.fade_in > 0.0 {
                    af.push_str(&format!(
                        ",afade=t=in:st=0:d={}",
                        item.settings.fade_in.min(duration)
                    ));
                }
                if item.settings.fade_out > 0.0 {
                    let fade = item.settings.fade_out.min(duration);
                    af.push_str(&format!(",afade=t=out:st={}:d={fade}", duration - fade));
                }
            } else {
                args.extend(["-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo"].map(str::to_owned));
            }
            let name = format!("audio-{part:05}.mka");
            args.extend([
                "-vn".into(),
                "-t".into(),
                format!("{duration:.9}"),
                "-af".into(),
                af,
                "-c:a".into(),
                "pcm_s16le".into(),
                "-ar".into(),
                "48000".into(),
                "-ac".into(),
                "2".into(),
                work.join(&name).to_string_lossy().into_owned(),
            ]);
            run(&self.ffmpeg, &args, cancel, |_| {})?;
            writeln!(file, "file '{name}'\nduration {duration:.9}")?;
            part += 1;
            Ok(())
        };
        for item in &document.metadata.audio_items {
            render(None, (item.clip.timeline_start - cursor).max(0.0))?;
            render(Some(item), item.clip.duration())?;
            cursor = item.clip.timeline_end();
        }
        render(None, (total - cursor).max(0.0))?;
        drop(file);
        Ok(list)
    }
}
