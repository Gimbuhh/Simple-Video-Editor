use editor_core::{Clip, ClipId, Command, Editor, FrameRate, SourceId, Timeline};
use project_store::*;

fn editor() -> ProjectEditor {
    let source: MediaSource = serde_json::from_value(serde_json::json!({
        "id":1,"path":"C:\\recording.mp4","duration":20.0,"width":320,"height":180,
        "display_width":320.0,"display_height":180.0,"rate":{"numerator":30,"denominator":1},
        "codec":"h264","audio":[{"index":1,"label":"Game","channels":2}],
        "transfer":"bt709","primaries":"bt709","matrix":"bt709","range":"tv","pixel_format":"yuv420p"
    }))
    .unwrap();
    let clips = vec![
        Clip {
            id: ClipId(1),
            source: SourceId(1),
            source_in: 0.0,
            source_out: 4.0,
            timeline_start: 0.0,
        },
        Clip {
            id: ClipId(2),
            source: SourceId(1),
            source_in: 8.0,
            source_out: 10.0,
            timeline_start: 4.0,
        },
    ];
    Editor::with_metadata(
        Timeline::new(clips).unwrap(),
        ProjectMetadata {
            sources: vec![source],
            ..Default::default()
        },
    )
    .unwrap()
}

fn effects() -> ClipSettings {
    ClipSettings {
        video_fade_in: 0.5,
        video_fade_out: 0.75,
        crossfade_in: 1.0,
        fade_in: 0.25,
        ..Default::default()
    }
}

#[test]
fn video_effects_save_as_schema_4_and_roundtrip() {
    let mut editor = editor();
    assert_eq!(SavedProject::capture(&editor).version, 2);
    editor
        .metadata_mut()
        .adjustments
        .insert(ClipId(2), effects());
    let document = SavedProject::capture(&editor);
    assert_eq!(
        document.version, 4,
        "v1.2 must refuse files it would open without fades"
    );
    document.validate().unwrap();
    let json = serde_json::to_value(&document).unwrap();
    let restored: SavedProject = serde_json::from_value(json).unwrap();
    assert_eq!(restored, document);
    let older = SavedProject {
        version: 3,
        ..document.clone()
    };
    assert!(
        older.validate().is_err(),
        "a version 3 file cannot claim video effects"
    );
    // Files from earlier versions have no effect fields and still load.
    let mut legacy = serde_json::to_value(SavedProject::capture(&self::editor())).unwrap();
    legacy["metadata"]["adjustments"] = serde_json::json!({"1": {"gain_db": -3.0}});
    let legacy: SavedProject = serde_json::from_value(legacy).unwrap();
    legacy.validate().unwrap();
    assert!(!legacy.metadata.adjustments[&ClipId(1)].has_video_effects());
}

#[test]
fn invalid_effect_lengths_are_rejected() {
    for change in [
        |s: &mut ClipSettings| s.video_fade_in = -0.1,
        |s: &mut ClipSettings| s.video_fade_out = f64::NAN,
        |s: &mut ClipSettings| s.video_fade_out = 2.5,
        |s: &mut ClipSettings| s.crossfade_in = f64::INFINITY,
        |s: &mut ClipSettings| s.crossfade_in = 2.5,
    ] {
        let mut editor = editor();
        let mut settings = ClipSettings::default();
        change(&mut settings);
        editor
            .metadata_mut()
            .adjustments
            .insert(ClipId(2), settings);
        let mut document = SavedProject::capture(&editor);
        document.version = 4;
        assert!(document.validate().is_err());
    }
}

#[test]
fn crossfade_applies_only_between_touching_sections() {
    let mut editor = editor();
    editor
        .metadata_mut()
        .adjustments
        .insert(ClipId(2), effects());
    let clips = editor.timeline().clips().to_vec();
    let adjustments = &editor.metadata().adjustments;
    assert_eq!(active_crossfade(&clips, adjustments, 1), 1.0);
    assert_eq!(active_crossfade(&clips, adjustments, 0), 0.0);
    assert!(touching_previous(&clips, 1).is_some());
    let mut apart = clips.clone();
    apart[1].timeline_start = 4.5;
    assert_eq!(active_crossfade(&apart, adjustments, 1), 0.0);
    assert!(touching_previous(&apart, 1).is_none());
    // A crossfade never exceeds the shorter section.
    let mut long = adjustments.clone();
    long.get_mut(&ClipId(2)).unwrap().crossfade_in = 2.0;
    let mut short = clips.clone();
    short[0].source_out = 1.5;
    short[1].timeline_start = 1.5;
    assert_eq!(active_crossfade(&short, &long, 1), 1.5);
}

#[test]
fn split_keeps_starting_effects_on_the_first_part_and_ending_effects_on_the_second() {
    let mut editor = editor();
    editor
        .metadata_mut()
        .adjustments
        .insert(ClipId(2), effects());
    edit_project(
        &mut editor,
        Command::Split {
            clip: ClipId(2),
            source_time: 9.0,
            rate: FrameRate::new(30, 1).unwrap(),
        },
    )
    .unwrap();
    let clips = editor.timeline().clips();
    assert_eq!(clips.len(), 3);
    let first = &editor.metadata().adjustments[&clips[1].id];
    let second = &editor.metadata().adjustments[&clips[2].id];
    assert_eq!(clips[1].id, ClipId(2));
    assert_eq!(
        (
            first.video_fade_in,
            first.crossfade_in,
            first.video_fade_out
        ),
        (0.5, 1.0, 0.0)
    );
    assert_eq!(
        (
            second.video_fade_in,
            second.crossfade_in,
            second.video_fade_out
        ),
        (0.0, 0.0, 0.75)
    );
    // Effects longer than the new parts are shortened to fit them.
    assert!(first.crossfade_in <= clips[1].duration());
    SavedProject::capture(&editor).validate().unwrap();
    assert!(editor.undo());
    assert_eq!(editor.metadata().adjustments[&ClipId(2)], effects());
}

#[test]
fn separated_audio_takes_sound_settings_but_not_video_effects() {
    let mut editor = editor();
    editor
        .metadata_mut()
        .adjustments
        .insert(ClipId(2), effects());
    let audio = separate_audio(&mut editor, ClipId(2)).unwrap();
    let item = editor
        .metadata()
        .audio_items
        .iter()
        .find(|a| a.clip.id == audio)
        .unwrap();
    assert_eq!(item.settings.fade_in, 0.25);
    assert!(!item.settings.has_video_effects());
    assert!(editor.metadata().adjustments[&ClipId(2)].has_video_effects());
    SavedProject::capture(&editor).validate().unwrap();
}
