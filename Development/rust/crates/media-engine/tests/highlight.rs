use editor_core::SourceId;
use media_engine::*;
use std::path::PathBuf;
use std::sync::atomic::Ordering;

#[test]
#[ignore = "requires generated media and the pinned native bundle"]
fn highlight_detects_arc_abstains_on_static_caches_and_cleans_up() {
    let root = PathBuf::from(std::env::var_os("SVE_MEDIA_FIXTURES").unwrap());
    let tools = Tools::discover(root.join("highlight-tests")).unwrap();
    let cancel = uncancelled();

    // 1. Clear audiovisual action arc at 14..20 s inside a 32 s recording.
    let arc_path = root.join("highlight-arc.mp4");
    let arc_args = vec![
        "-v".into(),
        "error".into(),
        "-y".into(),
        "-f".into(),
        "lavfi".into(),
        "-i".into(),
        "color=c=0x1e2832:s=320x180:r=24:d=32,geq=lum='if(between(T,14,20),128+90*sin(X/6+T*24)*cos(Y/6-T*18),64+6*sin(X/40+T))':cb=128:cr=128".into(),
        "-f".into(),
        "lavfi".into(),
        "-i".into(),
        "aevalsrc='if(between(t,14,20),0.55*sin(2*PI*(320+260*sin(5*t))*t)+0.25*sin(2*PI*1400*t),0.04*sin(2*PI*220*t))':s=48000:d=32".into(),
        "-c:v".into(),
        "libx264".into(),
        "-preset".into(),
        "ultrafast".into(),
        "-pix_fmt".into(),
        "yuv420p".into(),
        "-c:a".into(),
        "aac".into(),
        "-b:a".into(),
        "128k".into(),
        arc_path.to_string_lossy().into_owned(),
    ];
    run(&tools.ffmpeg, &arc_args, &cancel, |_| {}).unwrap();
    let arc_source = tools.probe(&arc_path, SourceId(1), &cancel).unwrap();

    // Verify immediate cancellation works before starting FFmpeg.
    let pre_cancelled = uncancelled();
    pre_cancelled.store(true, Ordering::Release);
    assert!(
        tools
            .suggest_highlight(&arc_source, HighlightOptions::default(), &pre_cancelled)
            .is_err()
    );

    let report = tools
        .suggest_highlight(&arc_source, HighlightOptions::default(), &cancel)
        .unwrap();
    let suggestion = report
        .suggestion
        .as_ref()
        .expect("Expected highlight suggestion on clear action arc");
    assert!(
        suggestion.start >= 8.0 && suggestion.start <= 14.5,
        "Unexpected highlight start: {suggestion:?}"
    );
    assert!(
        suggestion.end >= 20.0 && suggestion.end <= 27.5,
        "Unexpected highlight end: {suggestion:?}"
    );

    // Second run must hit disk cache (0 ms extraction) with identical bounds.
    let cached = tools
        .suggest_highlight(&arc_source, HighlightOptions::default(), &cancel)
        .unwrap();
    assert_eq!(cached.suggestion, report.suggestion);
    assert_eq!(cached.audio_extract_ms, 0);
    assert_eq!(cached.video_extract_ms, 0);

    // 2. Negative control: static screen with loud audio burst must abstain.
    let static_path = root.join("highlight-static-loud.mp4");
    let static_args = vec![
        "-v".into(),
        "error".into(),
        "-y".into(),
        "-f".into(),
        "lavfi".into(),
        "-i".into(),
        "color=c=0x222222:s=320x180:r=24:d=24".into(),
        "-f".into(),
        "lavfi".into(),
        "-i".into(),
        "aevalsrc='if(between(t,10,14),0.65*sin(2*PI*(500+300*sin(8*t))*t),0.02*sin(2*PI*220*t))':s=48000:d=24".into(),
        "-c:v".into(),
        "libx264".into(),
        "-preset".into(),
        "ultrafast".into(),
        "-pix_fmt".into(),
        "yuv420p".into(),
        "-c:a".into(),
        "aac".into(),
        "-b:a".into(),
        "128k".into(),
        static_path.to_string_lossy().into_owned(),
    ];
    run(&tools.ffmpeg, &static_args, &cancel, |_| {}).unwrap();
    let static_source = tools.probe(&static_path, SourceId(2), &cancel).unwrap();
    let negative = tools
        .suggest_highlight(&static_source, HighlightOptions::default(), &cancel)
        .unwrap();
    assert!(
        negative.suggestion.is_none(),
        "Static screen with loud audio must abstain: {negative:?}"
    );

    // Clear generated cache must remove the cached highlight JSON entries.
    let (deleted, _) = tools.clear_cache(&[arc_path, static_path]).unwrap();
    assert!(deleted >= 2, "Expected highlight cache files to be removed");
}
