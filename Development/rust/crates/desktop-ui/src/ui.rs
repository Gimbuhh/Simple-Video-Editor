mod audio_items;
mod audio_verification;
mod batch_export;
mod click_verification;
mod clip_actions;
mod header;
mod highlight;
mod icons;
mod inspector;
mod interaction_verification;
mod library;
mod preview_benchmark;
mod quick_clip;
mod tabs;
mod theme;
mod thumbnails;
mod timeline;
mod transitions;
mod transport;
use crate::playback::{Playback, Request};
use editor_core::{Clip, ClipId, Command, Editor, SourceId, Timeline};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Vec2};
#[cfg(test)]
use inspector::trim_input;
use media_engine::{Cancel, Tools, uncancelled};
use project_store::*;
use raw_window_handle::HasWindowHandle;
use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{Arc, atomic::Ordering, mpsc},
    time::{Duration, Instant},
};
use timeline::{clip_drag_cursor, clip_drag_mode, clip_hover_cursor, paint_waveform};
#[cfg(test)]
use transport::preview_scrubber;

enum Event {
    Tools(Result<Tools, String>),
    Imported(Vec<MediaSource>, Vec<String>, Option<f64>),
    Opened(Result<(SavedProject, PathBuf, bool), String>),
    Saved(Result<(SavedProject, PathBuf), String>),
    Recovery(u64, SavedProject, Result<(), String>),
    Waveform(MediaSource, Vec<f32>),
    Thumbnail(MediaSource, egui::ColorImage),
    Cache(Result<(usize, u64), String>),
    Progress(f64, String),
    Exported(Result<(PathBuf, bool), String>),
    BatchExported(Result<(usize, PathBuf, bool), String>),
    Missing(PathBuf, Vec<String>),
    Highlight {
        job_id: u64,
        clip_id: ClipId,
        source_id: SourceId,
        clip_in: f64,
        clip_out: f64,
        result: Result<media_engine::HighlightReport, String>,
    },
    IncomingClip(crate::startup::IncomingClipRequest),
    IncomingTabReady(
        Result<tabs::PreparedTab, String>,
        crate::startup::IncomingClipRequest,
    ),
    Update(Result<crate::updates::Release, String>),
}
#[derive(Clone)]
struct EventSender {
    sender: mpsc::Sender<Event>,
    context: egui::Context,
}
impl EventSender {
    fn send(&self, event: Event) -> bool {
        let sent = self.sender.send(event).is_ok();
        self.context.request_repaint();
        sent
    }
}
struct Drag {
    base: Timeline,
    clip: ClipId,
    start: f64,
    mode: u8,
    source_in: f64,
    source_out: f64,
    pointer_x: f32,
    playhead: f64,
    preview_source: f64,
}
type RelinkState = (PathBuf, Vec<String>, Vec<(String, PathBuf)>);
struct Scrub {
    owner: u8,
    resume: bool,
}
struct Settling {
    generation: Option<u64>,
    resume: bool,
    started: Instant,
    last_frame: Option<ClipId>,
}
struct Stepping {
    generation: Option<u64>,
    count: i32,
    trim: Option<(ClipId, bool)>,
}
pub struct EditorApp {
    // The actor must be destroyed before its native child window.
    playback: Option<Playback>,
    audio_playback: Option<crate::audio_playback::AudioPlayback>,
    selected_audio: Option<ClipId>,
    audio_drag: Option<Drag>,
    audio_preview: Option<Timeline>,
    video: platform_windows::VideoWindow,
    owner: isize,
    editor: ProjectEditor,
    tools: Option<Tools>,
    tx: EventSender,
    rx: mpsc::Receiver<Event>,
    jobs: Vec<std::thread::JoinHandle<()>>,
    cancel: Cancel,
    busy: bool,
    exporting: bool,
    progress: f64,
    message: String,
    message_expires_at: Option<Instant>,
    path: Option<PathBuf>,
    saved: SavedProject,
    dirty_cache: bool,
    selected: Option<ClipId>,
    library_selected: Option<SourceId>,
    library_preview: bool,
    search: String,
    playhead: f64,
    playing: bool,
    scrub: Option<Scrub>,
    settling: Option<Settling>,
    stepping: Option<Stepping>,
    ignore_scrub_until_release: bool,
    last_tick: Instant,
    generation: u64,
    request_key: String,
    volume: f64,
    zoom: f32,
    fit_timeline: bool,
    drag: Option<Drag>,
    preview_timeline: Option<Timeline>,
    waveforms: BTreeMap<SourceId, Arc<Vec<f32>>>,
    thumbnails: BTreeMap<SourceId, egui::TextureHandle>,
    timeline_thumbnails: Option<thumbnails::TimelineThumbnails>,
    transitions: transitions::TransitionPreviews,
    /// The request generation that plays a crossfade preview, with its
    /// timeline start and length, so player time maps back to the timeline.
    transition_request: Option<(u64, f64, f64)>,
    transition_notice: bool,
    /// Per-user Open with registration; a private registry tree during verification.
    pub(super) open_with: platform_windows::OpenWithRegistry,
    /// Update check state, saved to `update_path` (a test file during verification).
    pub(super) updates: crate::updates::UpdateState,
    pub(super) update_path: Option<PathBuf>,
    /// At most one network check per launch, or per time the user turns checks on.
    update_attempted: bool,
    /// GitHub mark for the More options menu, sized for the current pixel scale.
    pub(super) github_mark: Option<(u32, egui::TextureHandle)>,
    recovery: Arc<Recovery>,
    recovery_saved: Option<SavedProject>,
    recovery_tick: Instant,
    startup_recovery: Option<RecoveryClaim>,
    restoring: Option<RecoveryClaim>,
    close_approved: bool,
    settings: bool,
    hdr_preview: bool,
    software_preview: bool,
    preview_texture: Option<egui::TextureHandle>,
    preview_frame: Option<Arc<native_mpv::Frame>>,
    controls: BTreeMap<&'static str, Rect>,
    timeline_focus: Option<(egui::Id, ClipId)>,
    keyboard_menu: Option<(egui::Id, Pos2)>,
    verification: Option<crate::verification::Verification>,
    relink: Option<RelinkState>,
    startup_paths: Vec<PathBuf>,
    startup_add_to_timeline: bool,
    startup_suggest_highlight: bool,
    startup_apply_suggestion: bool,
    background_launch: bool,
    background_frames: u8,
    started_at: Instant,
    timeline_drop: Option<(Rect, f32, f32)>,
    window_title: String,
    highlight: highlight::HighlightState,
    quick_clip: quick_clip::QuickClipDialog,
    batch_export: batch_export::BatchExportDialog,
    active_tab_id: u64,
    next_tab_id: u64,
    tab_order: Vec<u64>,
    inactive_tabs: BTreeMap<u64, tabs::TabSlot>,
    inbox_stop: Cancel,
    pending_incoming: Vec<crate::startup::IncomingClipRequest>,
    /// A tab opened with "Open with" while the editor was busy; shown when free.
    pending_tab_switch: Option<u64>,
    incoming_tab_jobs: usize,
    left_collapsed: bool,
    inspector_tab: usize,
    toast: Option<(String, Instant)>,
    editing_title: Option<String>,
    title_focus_pending: bool,
    window_state_path: Option<PathBuf>,
}
impl EditorApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        launch: crate::startup::LaunchOptions,
        quick_clip_host: Option<crate::startup::QuickClipHost>,
        saved_window: Option<platform_windows::WindowPlacement>,
        persist_window: bool,
    ) -> media_engine::Result<Self> {
        let owner = match cc.window_handle()?.as_raw() {
            raw_window_handle::RawWindowHandle::Win32(h) => h.hwnd.get(),
            _ => return Err("Windows is required".into()),
        };
        if persist_window {
            platform_windows::apply_window_placement(owner, saved_window, launch.background);
        }
        let window_state_path = if persist_window {
            crate::startup::window_state_path()
        } else {
            None
        };
        let video = platform_windows::VideoWindow::new(owner)?;
        theme::configure(&cc.egui_ctx);
        let verification = crate::verification::Verification::arguments(&launch);
        let open_with = if verification.is_some() {
            platform_windows::OpenWithRegistry::sandbox(&format!("verify-{}", std::process::id()))
        } else {
            let registry = platform_windows::OpenWithRegistry::current_user();
            // A portable copy that was moved keeps Open with working from its new folder.
            if let Ok(exe) = std::env::current_exe() {
                let _ = registry.follow_moved_copy(&exe);
            }
            registry
        };
        // Verification never reaches the network; it injects a release instead.
        let update_path = match &verification {
            Some(test) => Some(test.directory.join("updates.json")),
            None => crate::updates::state_path(),
        };
        let updates = match (&verification, &update_path) {
            (None, Some(path)) => crate::updates::UpdateState::load(path),
            _ => Default::default(),
        };
        let data = if let Some(test) = &verification {
            test.directory.join("data")
        } else {
            PathBuf::from(
                std::env::var_os("LOCALAPPDATA")
                    .ok_or("Windows application data directory is unavailable")?,
            )
            .join("SimpleVideoEditor")
        };
        let recovery = Arc::new(Recovery::new(&data)?);
        let startup_paths = launch.paths;
        let left_collapsed = (launch.background || launch.add_to_timeline)
            && startup_paths.len() == 1
            && verification.is_none();
        // Explicit files take priority, as in v1.0.x. Other interrupted sessions
        // remain available on the next launch without filenames.
        let startup_recovery = if startup_paths.is_empty() {
            recovery.candidates().into_iter().next()
        } else {
            None
        };
        let editor = Editor::with_metadata(Timeline::default(), ProjectMetadata::default())?;
        let saved = SavedProject::capture(&editor);
        let (sender, rx) = mpsc::channel();
        let tx = EventSender {
            sender,
            context: cc.egui_ctx.clone(),
        };
        let sender = tx.clone();
        let cache = data.join("cache");
        let mut jobs = vec![std::thread::spawn(move || {
            let _ = sender.send(Event::Tools(
                Tools::discover(cache).map_err(|e| e.to_string()),
            ));
        })];
        let inbox_stop = uncancelled();
        if let Some(host) = quick_clip_host {
            let stop = inbox_stop.clone();
            let sender = tx.clone();
            jobs.push(std::thread::spawn(move || {
                while !stop.load(Ordering::Acquire) {
                    for request in host.drain_requests() {
                        if !sender.send(Event::IncomingClip(request)) {
                            return;
                        }
                    }
                    // Sleep in short slices so shutdown exits immediately.
                    for _ in 0..8 {
                        if stop.load(Ordering::Acquire) {
                            return;
                        }
                        std::thread::sleep(Duration::from_millis(50));
                    }
                }
            }));
        }
        let startup_toast = if verification.is_none()
            && !launch.background
            && std::env::var_os("SVE_VERIFY_LAUNCH_DIRECTORY").is_none()
            && let (Some(root), Ok(exe)) = (
                crate::startup::quick_clip_inbox_root(),
                std::env::current_exe(),
            ) {
            let count = crate::startup::reconcile_quick_clip_shortcuts(
                &root,
                &exe,
                env!("CARGO_PKG_VERSION"),
            );
            if count > 0 {
                let plural = if count == 1 { "" } else { "s" };
                Some((
                    format!(
                        "Updated Quick Clip shortcut{plural} to v{}",
                        env!("CARGO_PKG_VERSION")
                    ),
                    Instant::now(),
                ))
            } else {
                None
            }
        } else {
            None
        };
        Ok(Self {
            playback: None,
            audio_playback: None,
            selected_audio: None,
            audio_drag: None,
            audio_preview: None,
            video,
            owner,
            editor,
            tools: None,
            tx,
            rx,
            jobs,
            cancel: uncancelled(),
            busy: false,
            exporting: false,
            progress: 0.0,
            message: "Starting media tools…".into(),
            message_expires_at: None,
            path: None,
            saved,
            dirty_cache: false,
            selected: None,
            library_selected: None,
            library_preview: false,
            search: String::new(),
            playhead: 0.0,
            playing: false,
            scrub: None,
            settling: None,
            stepping: None,
            ignore_scrub_until_release: false,
            last_tick: Instant::now(),
            generation: 0,
            request_key: String::new(),
            volume: 70.0,
            zoom: 90.0,
            fit_timeline: false,
            drag: None,
            preview_timeline: None,
            waveforms: BTreeMap::new(),
            thumbnails: BTreeMap::new(),
            timeline_thumbnails: None,
            transitions: Default::default(),
            transition_request: None,
            transition_notice: false,
            open_with,
            update_attempted: verification.is_some(),
            github_mark: None,
            updates,
            update_path,
            recovery,
            recovery_saved: None,
            recovery_tick: Instant::now(),
            startup_recovery,
            restoring: None,
            close_approved: false,
            settings: false,
            hdr_preview: true,
            software_preview: launch.software_preview
                || std::env::args_os().any(|a| a == "--software-preview"),
            preview_texture: None,
            preview_frame: None,
            controls: BTreeMap::new(),
            timeline_focus: None,
            keyboard_menu: None,
            verification,
            relink: None,
            startup_paths,
            startup_add_to_timeline: launch.add_to_timeline,
            startup_suggest_highlight: launch.suggest_highlight,
            startup_apply_suggestion: launch.apply_suggestion,
            background_launch: launch.background,
            background_frames: 0,
            started_at: Instant::now(),
            timeline_drop: None,
            window_title: String::new(),
            highlight: highlight::HighlightState::default(),
            quick_clip: quick_clip::QuickClipDialog::default(),
            batch_export: batch_export::BatchExportDialog::default(),
            active_tab_id: 1,
            next_tab_id: 1,
            tab_order: vec![1],
            inactive_tabs: BTreeMap::new(),
            inbox_stop,
            pending_incoming: Vec::new(),
            pending_tab_switch: None,
            incoming_tab_jobs: 0,
            left_collapsed,
            inspector_tab: 0,
            toast: startup_toast,
            editing_title: None,
            title_focus_pending: false,
            window_state_path,
        })
    }
    pub(super) fn show_toast(&mut self, text: String) {
        self.toast = Some((text, Instant::now()));
    }
    pub(super) fn set_message(&mut self, text: impl Into<String>) {
        self.message = text.into();
        self.message_expires_at = None;
    }
    pub(super) fn set_transient_message(&mut self, text: impl Into<String>, seconds: f64) {
        self.message = text.into();
        self.message_expires_at = Some(Instant::now() + Duration::from_secs_f64(seconds));
    }
    pub(super) fn clear_message(&mut self) {
        self.message.clear();
        self.message_expires_at = None;
    }
    fn project_display_name(&self) -> String {
        if let Some(title) = self.editor.metadata().title.as_deref().map(str::trim)
            && !title.is_empty()
        {
            return title.to_owned();
        }
        self.path
            .as_ref()
            .and_then(|p| p.file_stem())
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Untitled".into())
    }
    fn commit_project_title(&mut self, raw: String) {
        let trimmed = raw.trim();
        let next = if trimmed.is_empty() || trimmed == "Untitled" {
            None
        } else {
            Some(trimmed.to_owned())
        };
        if self.editor.metadata().title != next {
            let mut metadata = self.editor.metadata().clone();
            metadata.title = next;
            self.metadata(metadata);
        }
    }
    fn dirty(&self) -> bool {
        self.dirty_cache
    }
    fn update_dirty(&mut self) {
        self.dirty_cache = SavedProject::capture(&self.editor) != self.saved;
    }
    fn history(&mut self, redo: bool) {
        if if redo {
            self.highlight.redo()
        } else {
            self.highlight.undo()
        } {
            self.playing = false;
            self.seek_to_active_highlight();
            return;
        }
        let previous_sources = self.interpreted_sources();
        self.editor.metadata_mut().view = self.current_view();
        if if redo {
            self.editor.redo()
        } else {
            self.editor.undo()
        } {
            self.playing = false;
            self.scrub = None;
            self.settling = None;
            self.stepping = None;
            self.drag = None;
            self.audio_drag = None;
            self.audio_preview = None;
            self.preview_timeline = None;
            self.ignore_scrub_until_release = true;
            match self.editor.metadata().view {
                Some(ViewSelection::Audio(id)) => {
                    self.selected_audio = Some(id);
                    self.library_preview = false;
                }
                Some(ViewSelection::Clip(id)) => {
                    self.selected_audio = None;
                    self.selected = Some(id);
                    self.library_preview = false;
                }
                Some(ViewSelection::Recording(id)) => {
                    self.selected_audio = None;
                    self.library_selected = Some(id);
                    self.library_preview = true;
                }
                None => {}
            }
            self.sync_source_caches(&previous_sources);
            self.sync_selection();
            self.playhead = if self.library_preview {
                0.0
            } else {
                self.selected_clip().map_or(0.0, |c| c.timeline_start)
            };
            self.update_dirty();
            self.request_key.clear();
        }
    }
    fn current_view(&self) -> Option<ViewSelection> {
        if self.library_preview {
            self.library_selected.map(ViewSelection::Recording)
        } else if let Some(id) = self.selected_audio {
            Some(ViewSelection::Audio(id))
        } else {
            self.selected.map(ViewSelection::Clip)
        }
    }
    fn sync_selection(&mut self) {
        if self.selected_audio.is_some_and(|id| {
            !self
                .editor
                .metadata()
                .audio_items
                .iter()
                .any(|a| a.clip.id == id)
        }) {
            self.selected_audio = None;
        }
        if self
            .selected
            .is_none_or(|id| !self.editor.timeline().clips().iter().any(|c| c.id == id))
        {
            self.selected = preview_at(
                self.editor.timeline(),
                self.editor.metadata(),
                self.playhead,
            )
            .map(|(id, _, _)| id)
            .or_else(|| self.editor.timeline().clips().first().map(|c| c.id));
        }
        if self
            .library_selected
            .is_none_or(|id| !self.editor.metadata().sources.iter().any(|s| s.id == id))
        {
            self.library_selected = self.editor.metadata().sources.first().map(|s| s.id);
        }
        if self.editor.timeline().clips().is_empty()
            && self.editor.metadata().audio_items.is_empty()
        {
            self.library_preview = self.library_selected.is_some();
        }
        if self.library_preview && self.library_selected.is_none() {
            self.library_preview = false;
        }
        if !self.library_preview
            && let Some(clip) = self.selected_clip()
        {
            self.library_selected = Some(clip.source);
        }
        self.playhead = self.playhead.clamp(0.0, self.preview_duration());
    }
    fn discard(&mut self) -> bool {
        self.playing = false;
        !self.dirty()
            || platform_windows::confirm(self.owner, "Discard unsaved changes?", "Unsaved project")
    }
    fn fail(&mut self, message: impl ToString) {
        self.set_message(message.to_string());
    }
    fn clear_preview(&mut self) {
        drop(self.playback.take());
        drop(self.audio_playback.take());
        self.timeline_thumbnails = None;
        self.preview_frame = None;
        self.preview_texture = None;
    }
    fn new_project(&mut self) {
        if self.busy || !self.discard() {
            return;
        }
        self.cancel.store(true, Ordering::Release);
        self.highlight.clear();
        self.clear_preview();
        self.cancel = uncancelled();
        self.editor =
            Editor::with_metadata(Timeline::default(), ProjectMetadata::default()).unwrap();
        self.saved = SavedProject::capture(&self.editor);
        self.update_dirty();
        self.path = None;
        self.playhead = 0.0;
        self.selected = None;
        self.selected_audio = None;
        self.audio_drag = None;
        self.audio_preview = None;
        self.library_selected = None;
        self.library_preview = false;
        self.search.clear();
        self.clear_message();
        self.request_key.clear();
        self.waveforms.clear();
        self.thumbnails.clear();
        self.scrub = None;
        self.settling = None;
        self.stepping = None;
        self.drag = None;
        self.preview_timeline = None;
        self.fit_timeline = false;
        self.recovery.clear();
        self.recovery_saved = None;
    }
    fn open_failed(&mut self, message: impl ToString) {
        if self.restoring.is_some() {
            self.startup_recovery = self.restoring.take();
        }
        self.fail(message);
    }
    fn timeline(&self) -> &Timeline {
        self.preview_timeline
            .as_ref()
            .unwrap_or(self.editor.timeline())
    }
    fn apply(&mut self, command: Command) {
        if self.busy && !self.exporting {
            return;
        }
        if self.selected_audio.is_some()
            && !matches!(&command, Command::Insert { .. } | Command::Append { .. })
        {
            self.apply_audio(command);
            return;
        }
        self.selected_audio = None;
        self.editor.metadata_mut().view = self.current_view();
        let fit_added = matches!(
            &command,
            Command::Append { .. } | Command::Insert { .. } | Command::Duplicate { .. }
        );
        let select_new = matches!(
            &command,
            Command::Split { .. }
                | Command::Duplicate { .. }
                | Command::Append { .. }
                | Command::Insert { .. }
        );
        let previous: std::collections::BTreeSet<_> = if select_new {
            self.editor
                .timeline()
                .clips()
                .iter()
                .map(|c| c.id)
                .collect()
        } else {
            Default::default()
        };
        match edit_project(&mut self.editor, command) {
            Ok(()) => {
                self.highlight.clear_history();
                self.playing = false;
                self.scrub = None;
                self.settling = None;
                self.stepping = None;
                self.library_preview = false;
                if select_new
                    && let Some(clip) = self
                        .editor
                        .timeline()
                        .clips()
                        .iter()
                        .find(|c| !previous.contains(&c.id))
                {
                    self.selected = Some(clip.id);
                    self.playhead = clip.timeline_start;
                    self.fit_timeline |= fit_added;
                }
                self.sync_selection();
                self.update_dirty();
                self.request_key.clear();
            }
            Err(error) => self.fail(error),
        }
    }
    fn metadata(&mut self, mut metadata: ProjectMetadata) {
        if self.busy && !self.exporting {
            return;
        }
        self.stepping = None;
        let view = self.current_view();
        self.editor.metadata_mut().view = view;
        metadata.view = view;
        let previous_sources = self.interpreted_sources();
        // The schema version follows the new settings, so the first fade or
        // separated audio item is validated as the newer format it needs.
        let document = SavedProject {
            version: metadata.schema_version(),
            metadata: metadata.clone(),
            ..SavedProject::capture(&self.editor)
        };
        match document.validate() {
            Ok(()) => {
                if let Err(e) = self.editor.apply_with_metadata(
                    Command::Replace {
                        clips: self.editor.timeline().clips().to_vec(),
                    },
                    metadata,
                ) {
                    self.fail(e);
                } else {
                    self.highlight.clear_history();
                }
                self.request_key.clear();
            }
            Err(e) => self.fail(e),
        }
        self.update_dirty();
        self.sync_source_caches(&previous_sources);
    }
    fn interpreted_sources(&self) -> BTreeMap<SourceId, MediaSource> {
        let metadata = self.editor.metadata();
        metadata
            .sources
            .iter()
            .map(|s| {
                (
                    s.id,
                    s.interpreted(
                        metadata
                            .interpretations
                            .get(&s.id)
                            .copied()
                            .unwrap_or_default(),
                    ),
                )
            })
            .collect()
    }
    fn sync_source_caches(&mut self, previous: &BTreeMap<SourceId, MediaSource>) {
        let current = self.interpreted_sources();
        prune_stale_source_caches(
            previous,
            &current,
            &mut self.waveforms,
            &mut self.thumbnails,
        );
        if let Some(active) = &self.highlight.active
            && current
                .get(&active.source_id)
                .is_none_or(|source| previous.get(&active.source_id) != Some(source))
        {
            self.highlight.clear();
        }
        if !self.background_launch && current.keys().any(|id| !self.waveforms.contains_key(id)) {
            self.start_waveforms();
        }
    }
    fn add(&mut self, ids: Vec<SourceId>) {
        self.add_at(ids, None);
    }
    fn add_at(&mut self, ids: Vec<SourceId>, position: Option<f64>) {
        let previous: std::collections::BTreeSet<_> = self
            .editor
            .timeline()
            .clips()
            .iter()
            .map(|c| c.id)
            .collect();
        let sections = ids
            .iter()
            .filter_map(|id| self.editor.metadata().sources.iter().find(|s| s.id == *id))
            .map(|s| {
                (
                    Clip {
                        id: ClipId(0),
                        source: s.id,
                        source_in: 0.0,
                        source_out: s.duration,
                        timeline_start: 0.0,
                    },
                    s.rate,
                )
            })
            .collect();
        self.apply(if let Some(position) = position {
            Command::Insert {
                sections,
                position,
                snap: 10.0 / f64::from(self.zoom),
            }
        } else {
            Command::Append {
                sections: sections.into_iter().map(|(clip, _)| clip).collect(),
            }
        });
        if let Some(clip) = self
            .editor
            .timeline()
            .clips()
            .iter()
            .find(|c| !previous.contains(&c.id))
            .cloned()
        {
            self.selected = Some(clip.id);
            self.library_preview = false;
            self.seek(clip.timeline_start);
        }
    }
    fn seek(&mut self, time: f64) {
        self.stepping = None;
        self.playhead = time.clamp(0.0, self.preview_duration());
        if !self.library_preview
            && let Some((id, source, _)) =
                preview_at(self.timeline(), self.editor.metadata(), self.playhead)
        {
            if self.selected_audio.is_none() {
                self.selected = Some(id);
            }
            self.library_selected = Some(source);
        }
        self.request_key.clear();
    }
    fn step_frame(&mut self, direction: i32) {
        self.playing = false;
        self.scrub = None;
        self.settling = None;
        if !self.library_preview
            && direction < 0
            && let Some((id, source, time)) =
                preview_at(self.timeline(), self.editor.metadata(), self.playhead)
            && let (Some(clip), Some(source)) = (
                self.timeline().clips().iter().find(|c| c.id == id),
                self.editor
                    .metadata()
                    .sources
                    .iter()
                    .find(|s| s.id == source),
            )
            && time <= clip.source_in + 0.000001
        {
            self.seek(self.playhead - source.rate.frame_seconds());
            return;
        }
        if !self.library_preview && self.timeline().source_at(self.playhead).is_none() {
            self.seek(
                self.playhead
                    + f64::from(direction) * self.editor.metadata().output.rate.frame_seconds(),
            );
            return;
        }
        let count = (self
            .stepping
            .as_ref()
            .filter(|s| s.trim.is_none())
            .map_or(0, |s| s.count)
            + direction)
            .clamp(-120, 120);
        self.stepping = Some(Stepping {
            generation: None,
            count,
            trim: None,
        });
        self.request_key.clear();
    }
    fn play_intent(&self) -> bool {
        self.scrub
            .as_ref()
            .map(|s| s.resume)
            .or_else(|| self.settling.as_ref().map(|s| s.resume))
            .unwrap_or(self.playing)
    }
    fn toggle_playback(&mut self) {
        if self.stepping.take().is_some() {
            self.request_key.clear();
        }
        if let Some(scrub) = &mut self.scrub {
            scrub.resume = !scrub.resume;
            return;
        }
        if let Some(settling) = &mut self.settling {
            settling.resume = !settling.resume;
            return;
        }
        if self.playhead >= self.preview_duration() {
            self.seek(0.0);
        }
        if self
            .playback
            .as_ref()
            .is_some_and(|p| p.status().error.is_some())
        {
            self.request_key.clear();
        }
        self.playing = !self.playing && self.preview_duration() > 0.0;
        self.last_tick = Instant::now();
    }
    fn begin_scrub(&mut self, owner: u8) {
        if self.ignore_scrub_until_release || self.scrub.is_some() {
            return;
        }
        let resume = self.play_intent();
        self.stepping = None;
        self.highlight.preview_end = None;
        self.request_key.clear();
        self.settling = None;
        self.scrub = Some(Scrub { owner, resume });
        self.playing = false;
    }
    fn end_scrub(&mut self, resume: Option<bool>) {
        if let Some(scrub) = self.scrub.take() {
            let time = settle_preview_time(
                self.timeline(),
                self.editor.metadata(),
                self.playhead,
                if self.library_preview {
                    self.library_selected
                } else {
                    None
                },
            );
            let resume = resume.unwrap_or(scrub.resume);
            self.finish_seek(time, resume, None);
        }
    }
    fn finish_seek(&mut self, time: f64, resume: bool, last_frame: Option<ClipId>) {
        self.seek(time);
        if !self.library_preview
            && preview_at(self.timeline(), self.editor.metadata(), time).is_none()
        {
            // Black gaps and audio-only projects have no video frame to await.
            self.settling = None;
            self.playing = resume && time < self.preview_duration();
        } else {
            self.settling = Some(Settling {
                generation: None,
                resume,
                started: Instant::now(),
                last_frame,
            });
        }
        self.request_key.clear();
    }
    fn click_clip(&mut self, clip: &Clip, bounds: Rect, x: f32, zoom: f32, video: bool) {
        let resume = self.play_intent();
        let mode = clip_drag_mode(bounds, x);
        let time = match mode {
            1 => clip.timeline_start,
            2 => (clip.timeline_end() - 0.000001).max(clip.timeline_start),
            _ => (clip.timeline_start + f64::from((x - bounds.left()) / zoom))
                .clamp(clip.timeline_start, clip.timeline_end() - 0.000001),
        };
        self.library_preview = false;
        self.scrub = None;
        self.playing = false;
        self.highlight.preview_end = None;
        self.finish_seek(time, resume, (video && mode == 2).then_some(clip.id));
    }
    fn preview_duration(&self) -> f64 {
        if self.library_preview {
            self.library_selected
                .and_then(|id| self.editor.metadata().sources.iter().find(|s| s.id == id))
                .map_or(0.0, |s| s.duration)
        } else {
            self.editor
                .metadata()
                .duration(self.timeline())
                .max(self.audio_preview.as_ref().map_or(0.0, Timeline::duration))
        }
    }
    fn preview_output(&self) -> OutputSettings {
        let mut output = self.editor.metadata().output.clone();
        if self.library_preview
            && let Some(source) = self
                .library_selected
                .and_then(|id| self.editor.metadata().sources.iter().find(|s| s.id == id))
        {
            let scale = (16384.0 / source.display_width.max(source.display_height)).min(1.0);
            output.width = ((source.display_width * scale).round() as u32)
                .max(2)
                .next_multiple_of(2);
            output.height = ((source.display_height * scale).round() as u32)
                .max(2)
                .next_multiple_of(2);
        }
        output
    }
    fn selected_clip(&self) -> Option<Clip> {
        if let Some(id) = self.selected_audio {
            return self
                .editor
                .metadata()
                .audio_items
                .iter()
                .find(|a| a.clip.id == id)
                .map(|a| a.clip.clone());
        }
        self.selected
            .and_then(|id| self.editor.timeline().clips().iter().find(|c| c.id == id))
            .cloned()
    }
    fn split(&mut self) {
        if !self.can_split() {
            return;
        }
        if let Some(id) = self.selected_audio {
            if let Some(c) = self.selected_clip()
                && let Some(source) = self
                    .editor
                    .metadata()
                    .sources
                    .iter()
                    .find(|s| s.id == c.source)
            {
                self.apply_audio(Command::Split {
                    clip: id,
                    source_time: c.source_in + self.playhead - c.timeline_start,
                    rate: source.rate,
                });
            }
            return;
        }
        if self.library_preview {
            return;
        }
        if let Some((id, source, time)) = self.timeline().source_at(self.playhead)
            && let Some(rate) = self
                .editor
                .metadata()
                .sources
                .iter()
                .find(|s| s.id == source)
                .map(|s| s.rate)
        {
            self.selected = Some(id);
            self.apply(Command::Split {
                clip: id,
                source_time: time,
                rate,
            });
        }
    }
    fn trim(&mut self, start: Option<f64>, end: Option<f64>) {
        if self.library_preview {
            return;
        }
        if let Some(clip) = self.selected_clip()
            && let Some(source) = self
                .editor
                .metadata()
                .sources
                .iter()
                .find(|s| s.id == clip.source)
                .cloned()
        {
            let retained = clip.source_in + self.playhead - clip.timeline_start;
            self.apply(Command::Trim {
                clip: clip.id,
                start: start.unwrap_or(clip.source_in),
                end: end.unwrap_or(clip.source_out),
                source_duration: source.duration,
                rate: source.rate,
            });
            if let Some(updated) = self.selected_clip() {
                let time = updated.timeline_start
                    + retained.clamp(
                        updated.source_in,
                        (updated.source_out - source.rate.frame_seconds()).max(updated.source_in),
                    )
                    - updated.source_in;
                self.seek(time);
            }
        }
    }
    fn quick_trim(&mut self, before: bool) {
        if !self.can_trim_selected(before) {
            return;
        }
        if self.selected_audio.is_some() {
            if let Some(c) = self.selected_clip()
                && self.playhead >= c.timeline_start
                && self.playhead < c.timeline_end()
            {
                let t = c.source_in + self.playhead - c.timeline_start;
                if before {
                    self.trim(Some(t), None);
                } else {
                    self.trim(None, Some(t));
                }
            }
            return;
        }
        if self.library_preview {
            return;
        }
        if let Some(clip) = self.selected_clip() {
            let relative = self.playhead - clip.timeline_start;
            if relative < 0.0 || relative >= clip.duration() {
                return;
            }
            let current = clip.source_in + relative;
            let status = self
                .playback
                .as_ref()
                .map(|p| p.status())
                .unwrap_or_default();
            // seek() invalidates the request key before the next UI tick
            // assigns a generation. An old ready status cannot acknowledge it.
            let current = if status.ready
                && status.generation == self.generation
                && !self.playing
                && !self.request_key.is_empty()
            {
                status.position.clamp(
                    clip.source_in,
                    (clip.source_out - 0.000001).max(clip.source_in),
                )
            } else {
                current
            };
            self.playing = false;
            self.scrub = None;
            self.settling = None;
            self.seek(clip.timeline_start + current - clip.source_in);
            self.stepping = Some(Stepping {
                generation: None,
                count: if before { 0 } else { 1 },
                trim: Some((clip.id, before)),
            });
        }
    }
    fn import(&mut self, paths: Vec<PathBuf>) {
        self.import_at(paths, None);
    }
    fn import_at(&mut self, paths: Vec<PathBuf>, position: Option<f64>) {
        let Some(tools) = self.tools.clone() else {
            return;
        };
        if self.busy || paths.is_empty() {
            return;
        }
        if paths.len() > 10_000_usize.saturating_sub(self.editor.metadata().sources.len()) {
            self.fail("The recording library is limited to 10,000 items");
            return;
        }
        self.busy = true;
        self.cancel = uncancelled();
        self.set_message("Reading recordings…");
        let tx = self.tx.clone();
        let cancel = self.cancel.clone();
        let next = self
            .editor
            .metadata()
            .sources
            .iter()
            .map(|s| s.id.0)
            .max()
            .unwrap_or(0)
            .checked_add(1)
            .filter(|n| n.checked_add(paths.len() as u64).is_some());
        let Some(next) = next else {
            self.busy = false;
            self.fail("The project has exhausted its recording identities");
            return;
        };
        self.jobs.push(std::thread::spawn(move || {
            let mut sources = Vec::new();
            let mut errors = Vec::new();
            for (i, path) in paths.iter().enumerate() {
                if cancel.load(Ordering::Acquire) {
                    break;
                }
                match tools.probe(path, SourceId(next + i as u64), &cancel) {
                    Ok(source) => sources.push(source),
                    Err(e) => errors.push(format!(
                        "{}: {e}",
                        path.file_name().unwrap_or_default().to_string_lossy()
                    )),
                }
            }
            let _ = tx.send(Event::Imported(sources, errors, position));
        }));
    }
    fn open(&mut self, path: PathBuf) {
        if self.busy || !self.discard() {
            return;
        }
        self.open_relinked(path, Vec::new());
    }
    fn open_relinked(&mut self, path: PathBuf, replacements: Vec<(String, PathBuf)>) {
        let Some(tools) = self.tools.clone() else {
            return;
        };
        if self.busy {
            return;
        }
        self.busy = true;
        self.cancel = uncancelled();
        self.set_message("Opening project…");
        let tx = self.tx.clone();
        let cancel = self.cancel.clone();
        let recovery = self.recovery.clone();
        let restoring = self.restoring.is_some();
        self.jobs.push(std::thread::spawn(move || {
            if replacements.is_empty() {
                match tools.project_sources(&path).and_then(|paths| {
                    paths
                        .into_iter()
                        .map(|p| {
                            media_path::RecordingPath::authorize(std::path::Path::new(&p))
                                .map(|a| (p, a.as_path().is_file()))
                                .map_err(Into::into)
                        })
                        .collect::<media_engine::Result<Vec<_>>>()
                }) {
                    Ok(paths) => {
                        let missing: Vec<_> = paths
                            .into_iter()
                            .filter(|(_, exists)| !exists)
                            .map(|(p, _)| p)
                            .collect();
                        if !missing.is_empty() {
                            let _ = tx.send(Event::Missing(path, missing));
                            return;
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(Event::Opened(Err(e.to_string())));
                        return;
                    }
                }
            }
            let result = (|| {
                let value = read_document(&path)?;
                let legacy = value.as_object().is_some_and(|m| {
                    m.iter()
                        .any(|(k, v)| k.eq_ignore_ascii_case("Version") && v.as_u64() == Some(1))
                });
                let document = tools.load_project_relinked(&path, &replacements, &cancel)?;
                if restoring {
                    recovery.save(&document)?;
                } else {
                    recovery.clear();
                }
                Ok((document, path, legacy))
            })()
            .map_err(|e: Box<dyn std::error::Error + Send + Sync>| e.to_string());
            let _ = tx.send(Event::Opened(result));
        }));
    }
    fn save(&mut self, force_dialog: bool) {
        if self.busy {
            return;
        }
        let path = if force_dialog || self.path.is_none() {
            match platform_windows::choose_files(self.owner, true, true) {
                Ok(paths) => paths.into_iter().next(),
                Err(e) => {
                    self.fail(e);
                    None
                }
            }
        } else {
            self.path.clone()
        };
        let Some(path) = path else { return };
        let document = SavedProject::capture(&self.editor);
        let tx = self.tx.clone();
        self.busy = true;
        let recovery = self.recovery.clone();
        self.jobs.push(std::thread::spawn(move || {
            let result = save_document(&path, &document)
                .map(|()| {
                    recovery.clear();
                    (document, path)
                })
                .map_err(|e| e.to_string());
            let _ = tx.send(Event::Saved(result));
        }));
    }
    fn export(&mut self) {
        let Some(tools) = self.tools.clone() else {
            return;
        };
        if self.busy {
            return;
        }
        let path = match platform_windows::choose_files(self.owner, true, false) {
            Ok(p) => p.into_iter().next(),
            Err(e) => {
                self.fail(e);
                None
            }
        };
        let Some(path) = path else { return };
        self.playing = false;
        self.busy = true;
        self.exporting = true;
        self.progress = 0.0;
        self.cancel = uncancelled();
        self.set_message("Preparing export…");
        let document = SavedProject::capture(&self.editor);
        let tx = self.tx.clone();
        let cancel = self.cancel.clone();
        self.jobs.push(std::thread::spawn(move || {
            let result = tools
                .export_adaptive(&document, &path, &cancel, |p| {
                    let _ = tx.send(Event::Progress(p.fraction, p.message));
                })
                .map(|gpu| (path, gpu))
                .map_err(|e| e.to_string());
            let _ = tx.send(Event::Exported(result));
        }));
    }
    fn start_waveforms(&mut self) {
        let Some(tools) = self.tools.clone() else {
            return;
        };
        let sources: Vec<_> = self
            .editor
            .metadata()
            .sources
            .iter()
            .filter(|s| !self.waveforms.contains_key(&s.id))
            .map(|s| {
                s.interpreted(
                    self.editor
                        .metadata()
                        .interpretations
                        .get(&s.id)
                        .copied()
                        .unwrap_or_default(),
                )
            })
            .collect();
        if sources.is_empty() {
            return;
        }
        for source in &sources {
            self.waveforms.insert(source.id, Arc::new(Vec::new()));
        }
        let waveform_sources = sources.clone();
        let waveform_tools = tools.clone();
        let waveform_tx = self.tx.clone();
        let waveform_cancel = self.cancel.clone();
        self.jobs.push(std::thread::spawn(move || {
            for source in waveform_sources {
                if waveform_cancel.load(Ordering::Acquire) {
                    break;
                }
                if let Ok(peaks) = waveform_tools.waveform(&source, &waveform_cancel) {
                    let _ = waveform_tx.send(Event::Waveform(source, peaks));
                }
            }
        }));
        let tx = self.tx.clone();
        let cancel = self.cancel.clone();
        self.jobs.push(std::thread::spawn(move || {
            for source in sources {
                if cancel.load(Ordering::Acquire) {
                    break;
                }
                if let Ok(image) = tools.thumbnail(&source, &cancel).and_then(read_thumbnail) {
                    let image = image.to_rgba8();
                    let color = egui::ColorImage::from_rgba_unmultiplied(
                        [image.width() as usize, image.height() as usize],
                        image.as_raw(),
                    );
                    let _ = tx.send(Event::Thumbnail(source, color));
                }
            }
        }));
    }
    fn is_current_source(&self, source: &MediaSource) -> bool {
        self.editor.metadata().sources.iter().any(|s| {
            s.id == source.id
                && s.interpreted(
                    self.editor
                        .metadata()
                        .interpretations
                        .get(&s.id)
                        .copied()
                        .unwrap_or_default(),
                ) == *source
        })
    }
    fn events(&mut self, ctx: &egui::Context) {
        while let Ok(event) = self.rx.try_recv() {
            match event {
                Event::Missing(path, missing) => {
                    self.busy = false;
                    self.relink = Some((path, missing, Vec::new()));
                    self.set_message("Locate the missing recordings to open this project");
                }
                Event::Tools(result) => match result {
                    Ok(tools) => {
                        self.tools = Some(tools);
                        self.clear_message();
                        let queued = std::mem::take(&mut self.pending_incoming);
                        for request in queued {
                            self.spawn_incoming_clip_tab(request);
                        }
                    }
                    Err(e) => self.fail(e),
                },
                Event::Imported(sources, errors, position) => {
                    self.busy = false;
                    let mut metadata = self.editor.metadata().clone();
                    let paths: Vec<_> = sources.iter().map(|s| s.path.clone()).collect();
                    let empty = metadata.sources.is_empty();
                    for source in sources {
                        if !metadata
                            .sources
                            .iter()
                            .any(|s| platform_windows::ordinal_ignore_case(&s.path, &source.path))
                        {
                            metadata.sources.push(source);
                        }
                    }
                    if empty && let Some(s) = metadata.sources.first() {
                        let scale = (16384.0 / s.display_width.max(s.display_height)).min(1.0);
                        metadata.output.width = ((s.display_width * scale).round() as u32)
                            .max(2)
                            .next_multiple_of(2);
                        metadata.output.height = ((s.display_height * scale).round() as u32)
                            .max(2)
                            .next_multiple_of(2);
                        metadata.output.rate = if s.rate.fps() <= 240.0 {
                            s.rate
                        } else {
                            editor_core::FrameRate::new(60, 1).unwrap()
                        };
                    }
                    self.metadata(metadata);
                    if position.is_some() {
                        let ids = paths
                            .iter()
                            .filter_map(|path| {
                                self.editor
                                    .metadata()
                                    .sources
                                    .iter()
                                    .find(|s| platform_windows::ordinal_ignore_case(&s.path, path))
                                    .map(|s| s.id)
                            })
                            .collect();
                        self.add_at(ids, position);
                    }
                    if self.library_selected.is_none() {
                        self.library_selected =
                            self.editor.metadata().sources.first().map(|s| s.id);
                        self.library_preview = self.library_selected.is_some()
                            && self.editor.timeline().clips().is_empty();
                        self.playhead = 0.0;
                        self.request_key.clear();
                    }
                    if self.startup_suggest_highlight {
                        self.startup_suggest_highlight = false;
                        let auto_apply = self.startup_apply_suggestion;
                        self.startup_apply_suggestion = false;
                        if let Some(clip) = self.editor.timeline().clips().first().cloned() {
                            self.selected = Some(clip.id);
                            self.selected_audio = None;
                            self.library_preview = false;
                            self.request_highlight(
                                clip.id,
                                self.background_launch,
                                auto_apply,
                                true,
                            );
                        }
                    }
                    if !self.background_launch {
                        self.start_waveforms();
                    }
                    if errors.is_empty() {
                        self.clear_message();
                    } else {
                        self.set_message(errors.join("\n"));
                    }
                }
                Event::Opened(result) => {
                    self.busy = false;
                    match result {
                        Ok((document, path, legacy)) => match document.clone().editor() {
                            Ok(editor) => {
                                self.clear_preview();
                                self.editor = editor;
                                let restored = self.restoring.is_some();
                                self.saved = if restored {
                                    SavedProject::capture(
                                        &Editor::with_metadata(
                                            Timeline::default(),
                                            ProjectMetadata::default(),
                                        )
                                        .unwrap(),
                                    )
                                } else {
                                    document
                                };
                                self.path = if legacy || restored { None } else { Some(path) };
                                self.update_dirty();
                                if let Some(claim) = self.restoring.take() {
                                    claim.discard();
                                }
                                self.selected = None;
                                self.selected_audio = None;
                                self.audio_drag = None;
                                self.audio_preview = None;
                                self.highlight.clear();
                                self.library_preview = false;
                                self.playhead = 0.0;
                                self.request_key.clear();
                                self.waveforms.clear();
                                self.thumbnails.clear();
                                self.recovery_saved = None;
                                self.scrub = None;
                                self.settling = None;
                                self.playing = false;
                                self.library_selected = None;
                                self.sync_selection();
                                self.start_waveforms();
                                if legacy {
                                    self.set_message(
                                        "Legacy project opened · Save a new copy; v1.0.x cannot read v1.1 projects",
                                    );
                                } else {
                                    self.set_transient_message("Project opened", 3.5);
                                }
                            }
                            Err(e) => self.open_failed(e),
                        },
                        Err(e) => self.open_failed(e),
                    }
                }
                Event::Saved(result) => {
                    self.busy = false;
                    match result {
                        Ok((document, path)) => {
                            self.saved = document;
                            self.update_dirty();
                            self.path = Some(path);
                            self.recovery_saved = None;
                            self.set_transient_message("Project saved", 3.5);
                        }
                        Err(e) => self.fail(e),
                    }
                }
                Event::Recovery(revision, document, result) => {
                    if revision == self.recovery.revision()
                        && self.recovery_saved.as_ref() == Some(&document)
                        && let Err(error) = result
                    {
                        self.recovery_saved = None;
                        self.set_message(format!("Recovery save failed; retrying: {error}"));
                    }
                }
                Event::Waveform(source, peaks) => {
                    if self.is_current_source(&source) {
                        self.waveforms.insert(source.id, Arc::new(peaks));
                    }
                }
                Event::Thumbnail(source, image) => {
                    if self.is_current_source(&source) {
                        self.thumbnails.insert(
                            source.id,
                            ctx.load_texture(
                                format!("thumbnail-{}", source.id.0),
                                image,
                                egui::TextureOptions::LINEAR,
                            ),
                        );
                    }
                }
                Event::Update(result) => {
                    // Failures stay quiet; the next launch tries again.
                    if let Ok(release) = result {
                        self.updates.latest = Some(release);
                        self.updates.checked = crate::updates::now();
                        self.save_update_state();
                    }
                }
                Event::Cache(result) => {
                    self.busy = false;
                    match result {
                        Ok((files, bytes)) => {
                            self.set_transient_message(
                                format!(
                                    "Cleared {files} cached previews · {:.1} MB",
                                    bytes as f64 / 1048576.0
                                ),
                                4.5,
                            );
                        }
                        Err(e) => self.fail(e),
                    }
                }
                Event::Progress(progress, message) => {
                    self.progress = progress;
                    self.set_message(message);
                }
                Event::Exported(result) => {
                    self.busy = false;
                    self.exporting = false;
                    match result {
                        Ok((path, gpu)) => {
                            self.set_transient_message(
                                format!(
                                    "Exported {} · {}",
                                    path.display(),
                                    if gpu { "NVIDIA" } else { "CPU" }
                                ),
                                6.0,
                            );
                        }
                        Err(e) => self.fail(e),
                    }
                }
                Event::BatchExported(result) => {
                    self.busy = false;
                    self.exporting = false;
                    match result {
                        Ok((count, dir, gpu)) => {
                            let plural = if count == 1 { "" } else { "s" };
                            let msg = format!(
                                "Exported {count} clip{plural} to {} · {}",
                                dir.display(),
                                if gpu { "NVIDIA" } else { "CPU" }
                            );
                            self.set_transient_message(msg, 6.0);
                            self.show_toast(format!("Exported {count} clip{plural} separately"));
                        }
                        Err(e) => self.fail(e),
                    }
                }
                Event::Highlight {
                    job_id,
                    clip_id,
                    source_id,
                    clip_in,
                    clip_out,
                    result,
                } => {
                    self.handle_highlight_event(
                        job_id, clip_id, source_id, clip_in, clip_out, result,
                    );
                }
                Event::IncomingClip(request) => {
                    if request.activate {
                        platform_windows::bring_to_front(self.owner);
                    }
                    self.spawn_incoming_clip_tab(request);
                }
                Event::IncomingTabReady(result, request) => {
                    self.handle_incoming_tab_ready(result, &request);
                }
            }
        }
        self.sync_highlight_validity();
        self.jobs.retain(|job| !job.is_finished());
    }
    fn shortcuts(&mut self, ctx: &egui::Context) {
        if self.busy && !self.exporting {
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.cancel.store(true, Ordering::Release);
            }
            return;
        }
        if self.relink.is_some() || self.startup_recovery.is_some() || self.quick_clip.open {
            return;
        }
        if egui::Popup::is_any_open(ctx) {
            return;
        }
        if ctx.input(|i| i.modifiers.command) {
            if ctx.input(|i| i.key_pressed(egui::Key::F)) {
                ctx.memory_mut(|m| m.request_focus(egui::Id::new("recording-search-input")));
                return;
            }
            if ctx.input(|i| i.key_pressed(egui::Key::I)) {
                if let Ok(paths) = platform_windows::choose_files(self.owner, false, false) {
                    self.import(paths);
                }
                return;
            }
            if ctx.input(|i| i.key_pressed(egui::Key::O)) {
                if let Ok(paths) = platform_windows::choose_files(self.owner, false, true)
                    && let Some(path) = paths.into_iter().next()
                {
                    self.open(path);
                }
                return;
            }
            if ctx.input(|i| i.key_pressed(egui::Key::N)) {
                self.new_project();
                return;
            }
            if ctx.input(|i| i.key_pressed(egui::Key::S)) {
                self.save(ctx.input(|i| i.modifiers.shift));
                return;
            }
        }
        let search = egui::Id::new("recording-search-input");
        if ctx.memory(|m| m.had_focus_last_frame(search))
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            self.search.clear();
            ctx.memory_mut(|m| m.surrender_focus(search));
            return;
        }
        let timeline_focused = self
            .timeline_focus
            .is_some_and(|(id, _)| ctx.memory(|m| m.has_focus(id)));
        if ctx.wants_keyboard_input() && !timeline_focused
            || self.busy && !self.exporting
            || self.relink.is_some()
            || self.startup_recovery.is_some()
        {
            return;
        }
        // A focused section owns editing keys, unlike an input field. Consume
        // Space before the section widget can also interpret it as activation.
        if timeline_focused
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Space))
        {
            self.toggle_playback();
        }
        ctx.input(|input| {
            if input.key_pressed(egui::Key::Escape) {
                self.end_scrub(Some(false));
                self.ignore_scrub_until_release = input.pointer.primary_down();
                if let Some(drag) = self.drag.take() {
                    self.playhead = drag.playhead;
                }
                self.preview_timeline = None;
                self.audio_drag = None;
                self.audio_preview = None;
                self.playing = false;
                self.highlight.clear();
                self.request_key.clear();
            }
            if input.key_pressed(egui::Key::Space) {
                self.toggle_playback();
            }
            if input.modifiers.command {
                if input.key_pressed(egui::Key::B) {
                    self.split();
                }
                if input.key_pressed(egui::Key::Z) {
                    if input.modifiers.shift {
                        self.history(true);
                    } else {
                        self.history(false);
                    }
                    self.request_key.clear();
                }
                if input.key_pressed(egui::Key::Y) {
                    self.history(true);
                    self.request_key.clear();
                }
                if input.key_pressed(egui::Key::S) {
                    self.save(input.modifiers.shift);
                }
            } else {
                if input.key_pressed(egui::Key::S) {
                    self.split();
                }
                if input.key_pressed(egui::Key::Delete)
                    && !self.library_preview
                    && let Some(clip) = self.selected_audio.or(self.selected)
                {
                    self.apply(Command::Delete { clip });
                    self.selected = None;
                }
                if input.modifiers.alt
                    && !self.library_preview
                    && let Some(clip) = self.selected_audio.or(self.selected)
                {
                    if input.key_pressed(egui::Key::ArrowLeft) {
                        self.apply(Command::Swap {
                            clip,
                            direction: -1,
                        });
                    }
                    if input.key_pressed(egui::Key::ArrowRight) {
                        self.apply(Command::Swap { clip, direction: 1 });
                    }
                    return;
                }
                if input.key_pressed(egui::Key::ArrowLeft) {
                    self.step_frame(-1);
                }
                if input.key_pressed(egui::Key::ArrowRight) {
                    self.step_frame(1);
                }
                if let Some(clip) = self.selected_clip() {
                    let time = clip.source_in + self.playhead - clip.timeline_start;
                    if input.key_pressed(egui::Key::Q) {
                        self.quick_trim(true);
                    }
                    if input.key_pressed(egui::Key::W) {
                        self.quick_trim(false);
                    }
                    if input.key_pressed(egui::Key::I) {
                        self.trim(Some(time), None);
                    }
                    if input.key_pressed(egui::Key::O) {
                        self.trim(None, Some(time));
                    }
                }
            }
        });
    }
}
impl eframe::App for EditorApp {
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw: &mut egui::RawInput) {
        if let Some(test) = &mut self.verification {
            // Injected events target this isolated context even when another
            // application has OS focus. Ordinary sessions retain native focus.
            if !test.capture_hold {
                raw.focused = true;
                // Keep renderer screenshots, but do not mix the user's native
                // pointer/keys with the verifier's isolated input sequence.
                raw.events
                    .retain(|event| matches!(event, egui::Event::Screenshot { .. }));
                raw.modifiers = egui::Modifiers::NONE;
            }
            if let Some(egui::Event::Key { modifiers, .. }) = test.input.first() {
                raw.modifiers = *modifiers;
            }
            raw.events.append(&mut test.input);
            raw.dropped_files.append(&mut test.dropped_files);
        }
    }
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if !ctx.input(|i| i.pointer.primary_down()) {
            self.ignore_scrub_until_release = false;
        }
        if self.background_launch {
            match self.background_frames {
                0 => {
                    platform_windows::send_to_bottom_inactive(self.owner);
                    self.background_frames = 1;
                    ctx.request_repaint();
                }
                1 => {
                    platform_windows::show_minimized_inactive(self.owner);
                    self.background_frames = 2;
                    self.started_at = Instant::now();
                }
                _ => {
                    if platform_windows::is_restored_visible(self.owner)
                        && self.started_at.elapsed() >= Duration::from_millis(500)
                    {
                        self.background_launch = false;
                        self.fit_timeline = true;
                        self.request_key.clear();
                        self.start_waveforms();
                    }
                }
            }
            if self.background_launch
                && (self.tools.is_none()
                    || self.busy
                    || self.highlight.pending.is_some()
                    || self.incoming_tab_jobs > 0
                    || !self.startup_paths.is_empty())
            {
                repaint_after(ctx, Duration::from_millis(100));
            }
        }
        self.events(ctx);
        if !self.busy
            && !self.exporting
            && let Some(id) = self.pending_tab_switch.take()
        {
            self.switch_to_tab(id);
        }
        self.check_for_updates();
        if self.tools.is_some()
            && !self.busy
            && self.startup_recovery.is_none()
            && !self.startup_paths.is_empty()
        {
            let paths = std::mem::take(&mut self.startup_paths);
            let add_to_timeline = std::mem::take(&mut self.startup_add_to_timeline);
            if paths.len() == 1 && crate::startup::is_project(&paths[0]) {
                self.startup_suggest_highlight = false;
                self.startup_apply_suggestion = false;
                self.open(paths[0].clone());
            } else if add_to_timeline {
                self.import_at(paths, Some(0.0));
            } else {
                self.import(paths);
            }
        }
        self.shortcuts(ctx);
        self.top(ctx);
        self.tab_bar(ctx);
        self.controls.remove("drag-thumbnail");
        if !self.background_launch
            && self.timeline_thumbnails.is_none()
            && !self.editor.metadata().sources.is_empty()
            && let Some(tools) = self.tools.clone()
        {
            self.timeline_thumbnails =
                Some(thumbnails::TimelineThumbnails::new(tools, ctx.clone()));
        }
        if let Some(cache) = &mut self.timeline_thumbnails {
            cache.begin(ctx);
        }
        self.timeline_drop = None;
        self.timeline_ui(ctx);
        if let Some(cache) = &self.timeline_thumbnails {
            cache.finish();
        }
        self.library(ctx);
        self.inspector(ctx);
        self.preview(ctx);
        self.drag_thumbnail(ctx);
        if !self.background_launch {
            self.playback(ctx);
        }
        self.quick_clip_modal(ctx);
        self.batch_export_modal(ctx);
        // Subtle fade-up toast pill anchored near the bottom center of the workspace
        // (pure egui surface, away from the native video child window so rounded
        // corners and soft drop shadows blend cleanly without GDI cutout boxes).
        if let Some((text, created)) = self.toast.clone() {
            let age = created.elapsed().as_secs_f32();
            let total = 2.8_f32;
            if age >= total {
                self.toast = None;
            } else {
                let alpha = if age < 0.18 {
                    age / 0.18
                } else if age > total - 0.32 {
                    ((total - age) / 0.32).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                let viewport = ctx.content_rect();
                let lift = (1.0 - alpha) * 6.0;
                egui::Area::new(egui::Id::new("studio-toast"))
                    .order(egui::Order::Foreground)
                    .interactable(false)
                    .pivot(Align2::CENTER_BOTTOM)
                    .fixed_pos(Pos2::new(
                        viewport.center().x,
                        viewport.bottom() - 20.0 + lift,
                    ))
                    .show(ctx, |ui| {
                        egui::Frame::new()
                            .fill(Color32::from_rgba_unmultiplied(
                                18,
                                21,
                                28,
                                (238.0 * alpha) as u8,
                            ))
                            .stroke(Stroke::new(
                                1.0,
                                theme::SUGGEST.gamma_multiply(0.55 * alpha),
                            ))
                            .corner_radius(egui::CornerRadius::same(16))
                            .inner_margin(egui::Margin::symmetric(12, 6))
                            .shadow(egui::Shadow {
                                offset: [0, 6],
                                blur: 18,
                                spread: 0,
                                color: Color32::from_black_alpha((120.0 * alpha) as u8),
                            })
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    let (r, _) =
                                        ui.allocate_exact_size(Vec2::splat(13.0), Sense::hover());
                                    icons::paint(
                                        ui.painter(),
                                        r.center(),
                                        12.0,
                                        icons::Icon::Sparkle,
                                        theme::SUGGEST.gamma_multiply(alpha),
                                    );
                                    ui.label(
                                        egui::RichText::new(&text)
                                            .size(12.2)
                                            .color(theme::TEXT.gamma_multiply(alpha)),
                                    );
                                });
                            });
                    });
                repaint_after(
                    ctx,
                    Duration::from_millis(if age < 0.22 || age > total - 0.36 {
                        16
                    } else {
                        120
                    }),
                );
            }
        }
        if let Some((path, missing, mut replacements)) = self.relink.take() {
            let mut keep = true;
            let mut load = false;
            let modal = egui::Modal::new(egui::Id::new("relink"))
                .frame(theme::modal_card_frame())
                .backdrop_color(Color32::from_black_alpha(175));
            let resp = modal.show(ctx, |ui| {
                ui.set_max_width(440.0);
                ui.spacing_mut().item_spacing.y = 8.0;
                ui.label(
                    egui::RichText::new("Locate Missing Recordings")
                        .font(FontId::new(15.5, egui::FontFamily::Name("ui-semibold".into())))
                        .color(theme::TEXT),
                );
                let index = replacements.len();
                ui.label(
                    egui::RichText::new(format!("Recording {} of {}", index + 1, missing.len()))
                        .size(12.2)
                        .color(theme::SECONDARY),
                );
                egui::Frame::new()
                    .fill(theme::RAIL)
                    .stroke(Stroke::new(1.0, theme::BORDER))
                    .corner_radius(egui::CornerRadius::same(8))
                    .inner_margin(egui::Margin::symmetric(10, 7))
                    .show(ui, |ui| {
                        ui.label(egui::RichText::new(&missing[index]).monospace().size(12.0).color(theme::TEXT));
                    });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if theme::studio_button(
                        ui,
                        theme::ButtonTone::Primary,
                        Some(icons::Icon::Folder),
                        None,
                        "Locate recording…",
                        Vec2::new(156.0, 30.0),
                        30.0,
                    )
                    .on_hover_text("Choose the same original recording in its new location. The current project stays open until all recordings pass validation.")
                    .clicked()
                    {
                        match platform_windows::choose_files(self.owner, false, false) {
                            Ok(paths) => {
                                if let Some(replacement) = paths.into_iter().next() {
                                    replacements.push((missing[index].clone(), replacement));
                                    if replacements.len() == missing.len() {
                                        keep = false;
                                        load = true;
                                    }
                                }
                            }
                            Err(e) => self.fail(e),
                        }
                    }
                    if theme::studio_button(
                        ui,
                        theme::ButtonTone::Ghost,
                        None,
                        None,
                        "Cancel",
                        Vec2::new(68.0, 30.0),
                        30.0,
                    )
                    .clicked()
                    {
                        keep = false;
                    }
                });
            });
            theme::paint_top_specular(
                &ctx.layer_painter(resp.response.layer_id),
                resp.response.rect,
                14.0,
            );
            if load {
                self.open_relinked(path, replacements);
            } else if keep {
                self.relink = Some((path, missing, replacements));
            } else if self.restoring.is_some() {
                self.startup_recovery = self.restoring.take();
            }
        }
        let dropped: Vec<_> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if !dropped.is_empty() && self.relink.is_none() && self.startup_recovery.is_none() {
            if dropped.len() == 1 && crate::startup::is_project(&dropped[0]) {
                self.open(dropped[0].clone());
            } else {
                let pointer = if self.verification.is_some() {
                    ctx.input(|i| i.pointer.latest_pos())
                } else {
                    platform_windows::cursor_position(self.owner)
                        .ok()
                        .map(|(x, y)| {
                            Pos2::new(
                                x as f32 / ctx.pixels_per_point(),
                                y as f32 / ctx.pixels_per_point(),
                            )
                        })
                };
                let position = self.timeline_drop.and_then(|(rect, origin, zoom)| {
                    pointer
                        .filter(|p| rect.contains(*p))
                        .map(|p| f64::from((p.x - origin) / zoom).max(0.0))
                });
                self.import_at(dropped, position);
            }
        }
        if self.recovery_tick.elapsed() > Duration::from_secs(2) && (!self.busy || self.exporting) {
            self.recovery_tick = Instant::now();
            let document = SavedProject::capture(&self.editor);
            if self.dirty() && self.recovery_saved.as_ref() != Some(&document) {
                self.recovery_saved = Some(document.clone());
                let recovery = self.recovery.clone();
                let revision = recovery.revision();
                let tx = self.tx.clone();
                self.jobs.push(std::thread::spawn(move || {
                    let result = recovery
                        .save_revision(&document, revision)
                        .map_err(|e| e.to_string());
                    let _ = tx.send(Event::Recovery(revision, document, result));
                }));
            }
        }
        if self.startup_recovery.is_some() && self.tools.is_some() && !self.busy {
            let modal = egui::Modal::new(egui::Id::new("recovery"))
                .frame(theme::modal_card_frame())
                .backdrop_color(Color32::from_black_alpha(175));
            let resp = modal.show(ctx, |ui| {
                ui.set_max_width(380.0);
                ui.spacing_mut().item_spacing.y = 8.0;
                ui.label(
                    egui::RichText::new("Recover Unsaved Project")
                        .font(FontId::new(
                            15.5,
                            egui::FontFamily::Name("ui-semibold".into()),
                        ))
                        .color(theme::TEXT),
                );
                ui.label(
                    egui::RichText::new(
                        "An unsaved session from a previous run is ready to restore.",
                    )
                    .size(12.4)
                    .color(theme::SECONDARY),
                );
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if theme::studio_button(
                        ui,
                        theme::ButtonTone::Primary,
                        None,
                        None,
                        "Recover",
                        Vec2::new(96.0, 30.0),
                        30.0,
                    )
                    .clicked()
                        && self.discard()
                        && let Some(claim) = self.startup_recovery.take()
                    {
                        let path = claim.path.clone();
                        self.restoring = Some(claim);
                        self.open_relinked(path, Vec::new());
                    }
                    if theme::studio_button(
                        ui,
                        theme::ButtonTone::Soft,
                        None,
                        None,
                        "Discard recovery",
                        Vec2::new(132.0, 30.0),
                        30.0,
                    )
                    .clicked()
                        && let Some(claim) = self.startup_recovery.take()
                    {
                        claim.discard();
                    }
                });
            });
            theme::paint_top_specular(
                &ctx.layer_painter(resp.response.layer_id),
                resp.response.rect,
                14.0,
            );
        }
        if ctx.input(|i| i.viewport().close_requested()) && !self.close_approved {
            if self.busy {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.set_transient_message("Cancel the active operation before closing", 3.5);
            } else if self.discard_all_tabs() {
                if !self.background_launch
                    && let Some(path) = &self.window_state_path
                    && let Some(placement) = platform_windows::get_window_placement(self.owner)
                {
                    let _ = crate::startup::save_window_placement(path, placement);
                }
                self.close_approved = true;
                // Leave the screen before the player and UI swap chains are
                // released, so their teardown never flashes a bare window.
                platform_windows::hide_window(self.owner);
                self.cancel.store(true, Ordering::Release);
                self.inbox_stop.store(true, Ordering::Release);
                self.recovery.clear();
            } else {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            }
        }
        if let Some(rect) = self.controls.get("preview").copied() {
            let scale = ctx.pixels_per_point();
            let holes = floating_rects(ctx)
                .into_iter()
                .map(|overlay| overlay.intersect(rect))
                .filter(|overlay| overlay.is_positive())
                .map(|overlay| {
                    (
                        ((overlay.left() * scale).floor() - (rect.left() * scale).round()) as i32,
                        ((overlay.top() * scale).floor() - (rect.top() * scale).round()) as i32,
                        ((overlay.right() * scale).ceil() - (rect.left() * scale).round()) as i32,
                        ((overlay.bottom() * scale).ceil() - (rect.top() * scale).round()) as i32,
                    )
                })
                .collect::<Vec<_>>();
            match self.video.occlude(&holes) {
                Ok(true) => ctx.request_repaint(),
                Ok(false) => {}
                Err(error) => {
                    self.video.layout(0, 0, 1, 1, false);
                    self.fail(error);
                }
            }
        }
        // Verification observes the final Windows region for this frame.
        self.verify(ctx);
        let project_name = self.project_display_name();
        let title = if project_name == "Untitled" {
            format!("Simple Video Editor v{}", env!("CARGO_PKG_VERSION"))
        } else {
            format!(
                "{project_name} — Simple Video Editor v{}",
                env!("CARGO_PKG_VERSION")
            )
        };
        if title != self.window_title {
            self.window_title.clone_from(&title);
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
        }
        if self.fit_timeline {
            ctx.request_repaint();
        }
        if self.playing || self.settling.is_some() || self.stepping.is_some() {
            // A running player wakes the UI with each new position (playback.rs), so this
            // timer only drives gaps, seeks and frame steps; the slow fallback keeps two
            // 60 Hz clocks out of step from redrawing about 120 times a second.
            let player_clock = self.playing
                && self.settling.is_none()
                && self.stepping.is_none()
                && (self.library_preview || self.timeline().source_at(self.playhead).is_some())
                && self.playback.as_ref().is_some_and(|p| {
                    let status = p.status();
                    status.ready && !status.paused
                });
            repaint_after(
                ctx,
                Duration::from_millis(if player_clock { 50 } else { 16 }),
            );
        } else if self.dirty() && (!self.busy || self.exporting) {
            repaint_after(
                ctx,
                Duration::from_secs(2).saturating_sub(self.recovery_tick.elapsed()),
            );
        }
        if let Some(test) = &self.verification {
            ctx.request_repaint_after(if test.launch_files {
                // Launch verification must rely on the same event wakeups as
                // ordinary startup; this is only its failure deadline.
                Duration::from_secs(31).saturating_sub(test.started.elapsed())
            } else if test.capture_hold
                && test.phase == crate::verification::VerifyPhase::CaptureHold
            {
                Duration::from_millis(250)
            } else {
                Duration::from_millis(16)
            });
        }
    }
}
impl Drop for EditorApp {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
        self.inbox_stop.store(true, Ordering::Release);
        self.highlight.cancel_pending();
        for tab in self.inactive_tabs.values_mut() {
            tab.highlight.cancel_pending();
        }
        drop(self.playback.take());
        drop(self.audio_playback.take());
        for job in self.jobs.drain(..) {
            let _ = job.join();
        }
        if self.close_approved {
            self.recovery.clear();
        }
    }
}

/// Repaints `delay` after this frame. egui fires `request_repaint_after` one predicted frame
/// (1/60 s) early, so a 16 ms request repainted at once and the editor redrew at the
/// monitor's full refresh rate (360 frames a second on a 360 Hz display) during playback.
pub(super) fn repaint_after(ctx: &egui::Context, delay: Duration) {
    let predicted = Duration::try_from_secs_f32(ctx.input(|i| i.predicted_dt)).unwrap_or_default();
    ctx.request_repaint_after(delay + predicted);
}

fn floating_rects(ctx: &egui::Context) -> Vec<Rect> {
    let areas = ctx.memory(|m| {
        m.areas()
            .visible_layer_ids()
            .into_iter()
            .filter(|layer| matches!(layer.order, egui::Order::Foreground | egui::Order::Tooltip))
            .filter_map(|layer| m.area_rect(layer.id).map(|rect| (layer, rect)))
            .collect::<Vec<_>>()
    });
    ctx.graphics(|g| {
        areas
            .into_iter()
            .filter(|(layer, _)| g.get(*layer).is_some_and(|paint| !paint.is_empty()))
            .map(|(_, rect)| rect)
            .collect()
    })
}

fn read_thumbnail(path: PathBuf) -> media_engine::Result<image::DynamicImage> {
    if std::fs::metadata(&path)?.len() > 128_000 {
        return Err("Cached thumbnail exceeds its limit".into());
    }
    let mut reader = image::ImageReader::open(path)?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(160);
    limits.max_image_height = Some(90);
    limits.max_alloc = Some(1024 * 1024);
    reader.limits(limits);
    Ok(reader.decode()?)
}
fn time(seconds: f64) -> String {
    let ms = (seconds.max(0.0) * 1000.0).round() as u64;
    format!("{:02}:{:02}.{:03}", ms / 60000, ms / 1000 % 60, ms % 1000)
}

#[cfg(test)]
mod accessibility_tests {
    use super::*;
    #[test]
    fn primary_editing_controls_expose_names_roles_and_values() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut start = 0.125;
        let mut end = 2.875;
        let mut position = 1.5;
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let label = ui.label("In");
                trim_input(ui, &mut start, ("trim-in", 1), label.id);
                let label = ui.label("Out");
                trim_input(ui, &mut end, ("trim-out", 1), label.id);
                preview_scrubber(ui, &mut position, 3.0);
                theme::transport_button(ui, theme::TransportIcon::Play, "Play (Space)");
            });
        });
        let tree = output
            .platform_output
            .accesskit_update
            .expect("Missing accessibility tree");
        for (name, value) in [("In", 0.125), ("Out", 2.875)] {
            let control = tree
                .nodes
                .iter()
                .find_map(|(_, node)| {
                    (node.role() == egui::accesskit::Role::SpinButton
                        && node.numeric_value() == Some(value))
                    .then_some(node)
                })
                .expect("Trim field lost its spinbox role or exact value");
            assert!(
                control.labelled_by().iter().any(|id| tree
                    .nodes
                    .iter()
                    .any(|(label_id, label)| label_id == id && label.value() == Some(name))),
                "Trim field is not associated with its visible label"
            );
        }
        assert!(
            tree.nodes
                .iter()
                .any(|(_, node)| node.role() == egui::accesskit::Role::Slider
                    && node.label() == Some("Preview position")
                    && node.numeric_value() == Some(1.5))
        );
        assert!(
            tree.nodes
                .iter()
                .any(|(_, node)| node.role() == egui::accesskit::Role::Button
                    && node.label() == Some("Play (Space)"))
        );
    }
}

fn prune_stale_source_caches<W, T>(
    previous: &BTreeMap<SourceId, MediaSource>,
    current: &BTreeMap<SourceId, MediaSource>,
    waveforms: &mut BTreeMap<SourceId, W>,
    thumbnails: &mut BTreeMap<SourceId, T>,
) {
    let keep = |id: &SourceId| {
        current
            .get(id)
            .is_some_and(|source| previous.get(id) == Some(source))
    };
    waveforms.retain(|id, _| keep(id));
    thumbnails.retain(|id, _| keep(id));
}

#[cfg(test)]
mod source_cache_tests {
    use super::*;

    fn test_source(id: u64, path: &str, duration: f64) -> MediaSource {
        MediaSource {
            id: SourceId(id),
            path: path.into(),
            duration,
            width: 2560,
            height: 1440,
            display_width: 2560.0,
            display_height: 1440.0,
            rotation: 0.0,
            sample_aspect_ratio: 1.0,
            rate: editor_core::FrameRate::new(60, 1).unwrap(),
            codec: "h264".into(),
            video_stream: 0,
            audio: vec![],
            transfer: "bt709".into(),
            primaries: "bt709".into(),
            matrix: "bt709".into(),
            range: "tv".into(),
            pixel_format: "yuv420p".into(),
            chroma_location: "left".into(),
        }
    }

    #[test]
    fn removing_and_reusing_source_id_evicts_stale_thumbnail_and_waveform() {
        let fortnite = test_source(1, r"E:\Clips\Fortnite.mp4", 180.0);
        let arc_raiders = test_source(1, r"E:\Clips\ARC_Raiders.mp4", 14.016);
        let sibling = test_source(2, r"E:\Clips\KeepMe.mp4", 30.0);

        let mut waveforms =
            BTreeMap::from([(SourceId(1), "fortnite-wf"), (SourceId(2), "keep-wf")]);
        let mut thumbnails =
            BTreeMap::from([(SourceId(1), "fortnite-thumb"), (SourceId(2), "keep-thumb")]);

        // Removing SourceId(1) drops its cached thumbnail and waveform while keeping sibling.
        let before_remove = BTreeMap::from([
            (SourceId(1), fortnite.clone()),
            (SourceId(2), sibling.clone()),
        ]);
        let after_remove = BTreeMap::from([(SourceId(2), sibling.clone())]);
        prune_stale_source_caches(
            &before_remove,
            &after_remove,
            &mut waveforms,
            &mut thumbnails,
        );
        assert!(!waveforms.contains_key(&SourceId(1)));
        assert!(!thumbnails.contains_key(&SourceId(1)));
        assert_eq!(waveforms.get(&SourceId(2)), Some(&"keep-wf"));
        assert_eq!(thumbnails.get(&SourceId(2)), Some(&"keep-thumb"));

        // Even if SourceId(1) is replaced directly without an intermediate empty state,
        // stale entries for the old recording are still evicted.
        waveforms.insert(SourceId(1), "fortnite-wf");
        thumbnails.insert(SourceId(1), "fortnite-thumb");
        let replaced = BTreeMap::from([(SourceId(1), arc_raiders), (SourceId(2), sibling.clone())]);
        prune_stale_source_caches(&before_remove, &replaced, &mut waveforms, &mut thumbnails);
        assert!(!waveforms.contains_key(&SourceId(1)));
        assert!(!thumbnails.contains_key(&SourceId(1)));
        assert_eq!(waveforms.get(&SourceId(2)), Some(&"keep-wf"));
        assert_eq!(thumbnails.get(&SourceId(2)), Some(&"keep-thumb"));

        // Changing color interpretation on SourceId(2) evicts its caches too.
        let reinterpreted =
            BTreeMap::from([(SourceId(2), sibling.interpreted(SourceInterpretation::Srgb))]);
        prune_stale_source_caches(
            &after_remove,
            &reinterpreted,
            &mut waveforms,
            &mut thumbnails,
        );
        assert!(!waveforms.contains_key(&SourceId(2)));
        assert!(!thumbnails.contains_key(&SourceId(2)));
    }
}
