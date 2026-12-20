use editor_core::{Clip, ClipId, FrameRate, SourceId};
use media_engine::*;
use project_store::*;
use std::path::{Path, PathBuf};

fn source(id: u64, path: &str, duration: f64) -> MediaSource {
    serde_json::from_value(serde_json::json!({
        "id": id, "path": path, "duration": duration, "width": 320, "height": 180,
        "display_width": 320.0, "display_height": 180.0, "rate": {"numerator": 30, "denominator": 1},
        "codec": "h264", "audio": [],
        "transfer": "bt709", "primaries": "bt709", "matrix": "bt709", "range": "tv", "pixel_format": "yuv420p"
    }))
    .unwrap()
}

fn clip(id: u64, source: u64, source_in: f64, source_out: f64, timeline_start: f64) -> Clip {
    Clip {
        id: ClipId(id),
        source: SourceId(source),
        source_in,
        source_out,
        timeline_start,
    }
}

fn document(sources: Vec<MediaSource>, clips: Vec<Clip>) -> SavedProject {
    SavedProject {
        version: 2,
        application_version: "1.3.0".into(),
        clips,
        metadata: ProjectMetadata {
            sources,
            output: OutputSettings {
                width: 320,
                height: 180,
                rate: FrameRate::new(30, 1).unwrap(),
                profile: ColorProfile::Sdr,
                codec: Codec::H264,
                quality: 30,
                gpu: false,
            },
            ..Default::default()
        },
    }
}

fn crossfade(document: &mut SavedProject, clip: u64, seconds: f64) {
    document
        .metadata
        .adjustments
        .entry(ClipId(clip))
        .or_default()
        .crossfade_in = seconds;
    document.version = document.metadata.schema_version();
}

#[test]
fn crossfade_parts_keep_every_frame_and_position() {
    let mut project = document(
        vec![source(1, "C:\\a.mp4", 10.0), source(2, "C:\\b.mp4", 10.0)],
        vec![clip(1, 1, 0.0, 2.0, 0.0), clip(2, 2, 1.0, 3.0, 2.0)],
    );
    let plain: u64 = segments(&project).unwrap().iter().map(|s| s.frames).sum();
    crossfade(&mut project, 2, 1.0);
    assert_eq!(project.version, 4, "video effects need the newer schema");
    let parts = segments(&project).unwrap();
    assert_eq!(parts.iter().map(|s| s.frames).sum::<u64>(), plain);
    assert_eq!(parts.len(), 3);
    assert_eq!(
        (parts[0].clip, parts[0].frames, parts[0].tail_frames),
        (Some(0), 45, 15)
    );
    let transition = parts[1].transition.expect("crossfade part");
    assert_eq!((transition.from, transition.to), (0, 1));
    assert_eq!(
        (transition.before, transition.after, parts[1].frames),
        (15, 15, 30)
    );
    assert_eq!(
        (parts[2].clip, parts[2].frames, parts[2].head_frames),
        (Some(1), 45, 15)
    );
}

#[test]
fn transition_windows_sit_on_the_timeline_around_each_cut() {
    let mut project = document(
        vec![source(1, "C:\\a.mp4", 10.0), source(2, "C:\\b.mp4", 10.0)],
        vec![clip(1, 1, 0.0, 2.0, 0.5), clip(2, 2, 1.0, 3.0, 2.5)],
    );
    assert!(transition_windows(&project).unwrap().is_empty());
    crossfade(&mut project, 2, 1.0);
    let windows = transition_windows(&project).unwrap();
    assert_eq!(windows.len(), 1);
    // The leading gap counts, so the window centres on the cut at 2.5 s.
    let window = windows[0];
    assert!((window.start - 2.0).abs() < 1e-9, "{}", window.start);
    assert!((window.duration - 1.0).abs() < 1e-9, "{}", window.duration);
    assert_eq!(window.frames, 30);
    assert_eq!((window.transition.from, window.transition.to), (0, 1));
    let preview = transition_preview_output(&OutputSettings {
        width: 3840,
        height: 1600,
        ..project.metadata.output.clone()
    });
    assert_eq!((preview.width, preview.height), (1280, 534));
    assert_eq!(preview.profile, ColorProfile::Sdr);
}

#[test]
fn crossfade_needs_touching_sections_and_keeps_a_frame_on_each_side() {
    let mut project = document(
        vec![source(1, "C:\\a.mp4", 10.0)],
        vec![clip(1, 1, 0.0, 2.0, 0.0), clip(2, 1, 4.0, 4.1, 2.5)],
    );
    crossfade(&mut project, 2, 0.09);
    // A gap between the sections disables the crossfade but keeps the setting.
    assert!(
        segments(&project)
            .unwrap()
            .iter()
            .all(|s| s.transition.is_none())
    );
    assert_eq!(
        active_crossfade(&project.clips, &project.metadata.adjustments, 1),
        0.0
    );
    project.clips[1].timeline_start = 2.0;
    // The incoming section has three frames: two play in the crossfade and
    // one stays outside it.
    let parts = segments(&project).unwrap();
    let transition = parts.iter().find_map(|s| s.transition).unwrap();
    assert_eq!((transition.before, transition.after), (1, 2));
    assert_eq!(parts.last().unwrap().frames, 1);
}

#[test]
fn fades_give_way_to_the_crossfade_on_its_side() {
    let segment = |head_frames, tail_frames| Segment {
        clip: Some(0),
        frames: 60,
        duration: 2.0,
        head_frames,
        tail_frames,
        transition: None,
    };
    let fades = ClipSettings {
        video_fade_in: 0.5,
        video_fade_out: 0.25,
        ..Default::default()
    };
    assert_eq!(
        video_fade_filters(&fades, &segment(0, 0)),
        ",fade=t=in:st=0:d=0.500000,fade=t=out:st=1.750000:d=0.250000"
    );
    assert_eq!(
        video_fade_filters(&fades, &segment(15, 0)),
        ",fade=t=out:st=1.750000:d=0.250000"
    );
    assert_eq!(video_fade_filters(&fades, &segment(15, 15)), "");
}

#[test]
fn preview_fades_use_source_time_and_leave_direct_filters_alone() {
    let fades = ClipSettings {
        video_fade_in: 0.5,
        video_fade_out: 1.0,
        ..Default::default()
    };
    assert_eq!(
        with_preview_fades("lavfi=[scale=320:180]".into(), &fades, 4.0, 6.0),
        "lavfi=[scale=320:180,fade=t=in:st=4.000000:d=0.500000,fade=t=out:st=5.000000:d=1.000000]"
    );
    assert_eq!(
        with_preview_fades("format=colormatrix=bt.709".into(), &fades, 4.0, 6.0),
        "format=colormatrix=bt.709"
    );
    let plain = source(1, "C:\\a.mp4", 10.0);
    let output = document(vec![], vec![]).metadata.output;
    assert!(direct_preview(&plain, &ClipSettings::default(), &output));
    assert!(
        !direct_preview(&plain, &fades, &output),
        "fades need the shared graph"
    );
}

fn average_rgb(tools: &Tools, path: &Path, time: f64) -> [f64; 3] {
    let bytes = run(
        &tools.ffmpeg,
        &[
            "-v".into(),
            "error".into(),
            "-nostdin".into(),
            "-ss".into(),
            format!("{time:.6}"),
            "-i".into(),
            path.to_string_lossy().into_owned(),
            "-frames:v".into(),
            "1".into(),
            "-vf".into(),
            "scale=32:18".into(),
            "-f".into(),
            "rawvideo".into(),
            "-pix_fmt".into(),
            "rgb24".into(),
            "-".into(),
        ],
        &uncancelled(),
        |_| {},
    )
    .unwrap();
    assert_eq!(bytes.len(), 32 * 18 * 3);
    let mut sum = [0.0; 3];
    for pixel in bytes.chunks_exact(3) {
        for (total, value) in sum.iter_mut().zip(pixel) {
            *total += f64::from(*value);
        }
    }
    sum.map(|v| v / (32.0 * 18.0))
}

fn assert_near(actual: [f64; 3], expected: [f64; 3], what: &str) {
    assert!(
        actual
            .iter()
            .zip(expected)
            .all(|(a, e)| (a - e).abs() <= 24.0),
        "{what}: {actual:?}, expected about {expected:?}"
    );
}

#[test]
#[ignore = "requires the pinned native bundle; run test-rust-media.ps1"]
fn generated_fades_and_crossfades_render_expected_pixels() {
    let root = PathBuf::from(std::env::var_os("SVE_MEDIA_FIXTURES").expect("fixture directory"));
    let tools = Tools::discover(root.join("cache")).unwrap();
    let cancel = uncancelled();
    let directory = root.join("video-fades");
    std::fs::create_dir_all(&directory).unwrap();
    // A is red until 2 s, then blue: blue appears only past A's trim.
    // B is green throughout, with frames available before its trim.
    let make = |name: &str, filter: &str| {
        let path = directory.join(name);
        run(
            &tools.ffmpeg,
            &["-v", "error", "-nostdin", "-y", "-f", "lavfi", "-i"]
                .map(str::to_owned)
                .into_iter()
                // Tag the generated colors as BT.709 so they read back exactly.
                .chain([format!(
                    "{filter},scale=out_color_matrix=bt709:out_range=tv,format=yuv420p"
                )])
                .chain(
                    [
                        "-c:v",
                        "libx264",
                        "-preset",
                        "veryfast",
                        "-g",
                        "1",
                        "-colorspace",
                        "bt709",
                        "-color_primaries",
                        "bt709",
                        "-color_trc",
                        "bt709",
                        "-color_range",
                        "tv",
                    ]
                    .map(str::to_owned),
                )
                .chain([path.to_string_lossy().into_owned()])
                .collect::<Vec<_>>(),
            &cancel,
            |_| {},
        )
        .unwrap();
        path
    };
    let a = make(
        "red-then-blue.mp4",
        "color=c=black:s=320x180:r=30:d=4,format=gbrp,geq=r='if(lt(T,2),255,0)':g='0':b='if(lt(T,2),0,255)'",
    );
    let b = make("green.mp4", "color=c=0x00ff00:s=320x180:r=30:d=4");
    let a = tools.probe(&a, SourceId(1), &cancel).unwrap();
    let b = tools.probe(&b, SourceId(2), &cancel).unwrap();
    let mut project = document(
        vec![a, b],
        vec![clip(1, 1, 0.0, 2.0, 0.0), clip(2, 2, 1.0, 3.0, 2.0)],
    );
    project.metadata.adjustments.insert(
        ClipId(1),
        ClipSettings {
            video_fade_in: 0.5,
            ..Default::default()
        },
    );
    project.metadata.adjustments.insert(
        ClipId(2),
        ClipSettings {
            video_fade_out: 0.5,
            ..Default::default()
        },
    );
    crossfade(&mut project, 2, 1.0);
    let path = directory.join("faded.mp4");
    let before = [
        file_hash(Path::new(&project.metadata.sources[0].path)).unwrap(),
        file_hash(Path::new(&project.metadata.sources[1].path)).unwrap(),
    ];
    tools.export(&project, &path, &cancel, |_| {}).unwrap();
    let verified = tools.probe(&path, SourceId(9), &cancel).unwrap();
    assert!(
        (verified.duration - 4.0).abs() < 0.1,
        "duration {}",
        verified.duration
    );

    let red = [255.0, 0.0, 0.0];
    let green = [0.0, 255.0, 0.0];
    assert_near(
        average_rgb(&tools, &path, 0.0),
        [0.0; 3],
        "fade in starts black",
    );
    assert_near(
        average_rgb(&tools, &path, 0.25),
        [128.0, 0.0, 0.0],
        "fade in halfway",
    );
    assert_near(average_rgb(&tools, &path, 1.0), red, "outgoing section");
    // The crossfade spans 1.5-2.5 s. At the cut, A shows its blue frames past
    // the trim and B its green frames before the trim, half each.
    assert_near(
        average_rgb(&tools, &path, 2.0),
        [0.0, 128.0, 128.0],
        "crossfade at the cut",
    );
    assert_near(average_rgb(&tools, &path, 3.0), green, "incoming section");
    assert_near(
        average_rgb(&tools, &path, 3.95),
        [0.0; 3],
        "fade out ends black",
    );
    let after = [
        file_hash(Path::new(&project.metadata.sources[0].path)).unwrap(),
        file_hash(Path::new(&project.metadata.sources[1].path)).unwrap(),
    ];
    assert_eq!(before, after, "recordings stay unchanged");
}
