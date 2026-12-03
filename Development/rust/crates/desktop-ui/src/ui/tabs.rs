use super::*;

pub(super) struct PreparedTab {
    pub editor: ProjectEditor,
    pub active_highlight: Option<highlight::ActiveHighlight>,
    pub message: String,
}

pub(super) struct TabSlot {
    pub editor: ProjectEditor,
    pub path: Option<PathBuf>,
    pub saved: SavedProject,
    pub dirty_cache: bool,
    pub selected: Option<ClipId>,
    pub selected_audio: Option<ClipId>,
    pub library_selected: Option<SourceId>,
    pub library_preview: bool,
    pub search: String,
    pub playhead: f64,
    pub zoom: f32,
    pub fit_timeline: bool,
    pub waveforms: BTreeMap<SourceId, Arc<Vec<f32>>>,
    pub thumbnails: BTreeMap<SourceId, egui::TextureHandle>,
    pub highlight: highlight::HighlightState,
    pub message: String,
}

impl TabSlot {
    pub fn empty() -> Self {
        let editor = Editor::with_metadata(Timeline::default(), ProjectMetadata::default())
            .expect("empty project editor must be valid");
        let saved = SavedProject::capture(&editor);
        Self {
            editor,
            path: None,
            saved,
            dirty_cache: false,
            selected: None,
            selected_audio: None,
            library_selected: None,
            library_preview: false,
            search: String::new(),
            playhead: 0.0,
            zoom: 90.0,
            fit_timeline: true,
            waveforms: BTreeMap::new(),
            thumbnails: BTreeMap::new(),
            highlight: highlight::HighlightState::default(),
            message: String::new(),
        }
    }

    pub fn from_prepared(prepared: PreparedTab) -> Self {
        let blank = Editor::with_metadata(Timeline::default(), ProjectMetadata::default())
            .expect("empty project editor must be valid");
        let saved = SavedProject::capture(&blank);
        let selected = prepared.editor.timeline().clips().first().map(|c| c.id);
        let library_selected = prepared.editor.metadata().sources.first().map(|s| s.id);
        let library_preview = selected.is_none() && library_selected.is_some();
        let dirty_cache = SavedProject::capture(&prepared.editor) != saved;
        let highlight = highlight::HighlightState {
            active: prepared.active_highlight,
            ..Default::default()
        };
        Self {
            editor: prepared.editor,
            path: None,
            saved,
            dirty_cache,
            selected,
            selected_audio: None,
            library_selected,
            library_preview,
            search: String::new(),
            playhead: 0.0,
            zoom: 90.0,
            fit_timeline: true,
            waveforms: BTreeMap::new(),
            thumbnails: BTreeMap::new(),
            highlight,
            message: prepared.message,
        }
    }
}

fn tab_label(path: Option<&PathBuf>, metadata: &ProjectMetadata) -> String {
    if let Some(path) = path
        && let Some(stem) = path.file_stem()
    {
        return stem.to_string_lossy().into_owned();
    }
    if let Some(source) = metadata.sources.first() {
        let path = std::path::Path::new(&source.path);
        if let Some(stem) = path.file_stem() {
            return stem.to_string_lossy().into_owned();
        }
        return source.name();
    }
    "Untitled".into()
}

impl EditorApp {
    pub(super) fn any_tab_dirty(&self) -> bool {
        self.dirty() || self.inactive_tabs.values().any(|tab| tab.dirty_cache)
    }

    pub(super) fn discard_all_tabs(&self) -> bool {
        !self.any_tab_dirty()
            || platform_windows::confirm(
                self.owner,
                "Discard unsaved changes across open tabs?",
                "Unsaved changes",
            )
    }

    fn take_active_as_slot(&mut self, replacement: TabSlot) -> TabSlot {
        let editor = std::mem::replace(&mut self.editor, replacement.editor);
        let path = std::mem::replace(&mut self.path, replacement.path);
        let saved = std::mem::replace(&mut self.saved, replacement.saved);
        let dirty_cache = std::mem::replace(&mut self.dirty_cache, replacement.dirty_cache);
        let selected = std::mem::replace(&mut self.selected, replacement.selected);
        let selected_audio =
            std::mem::replace(&mut self.selected_audio, replacement.selected_audio);
        let library_selected =
            std::mem::replace(&mut self.library_selected, replacement.library_selected);
        let library_preview =
            std::mem::replace(&mut self.library_preview, replacement.library_preview);
        let search = std::mem::replace(&mut self.search, replacement.search);
        let playhead = std::mem::replace(&mut self.playhead, replacement.playhead);
        let zoom = std::mem::replace(&mut self.zoom, replacement.zoom);
        let fit_timeline = std::mem::replace(&mut self.fit_timeline, replacement.fit_timeline);
        let waveforms = std::mem::replace(&mut self.waveforms, replacement.waveforms);
        let thumbnails = std::mem::replace(&mut self.thumbnails, replacement.thumbnails);
        let highlight = std::mem::replace(&mut self.highlight, replacement.highlight);
        let message = std::mem::replace(&mut self.message, replacement.message);
        TabSlot {
            editor,
            path,
            saved,
            dirty_cache,
            selected,
            selected_audio,
            library_selected,
            library_preview,
            search,
            playhead,
            zoom,
            fit_timeline,
            waveforms,
            thumbnails,
            highlight,
            message,
        }
    }

    fn reset_transient_interaction(&mut self) {
        self.playing = false;
        self.scrub = None;
        self.settling = None;
        self.stepping = None;
        self.drag = None;
        self.preview_timeline = None;
        self.audio_drag = None;
        self.audio_preview = None;
        self.recovery_saved = None;
        self.request_key.clear();
        self.preview_frame = None;
        self.preview_texture = None;
    }

    pub(super) fn switch_to_tab(&mut self, target_id: u64) {
        if target_id == self.active_tab_id || self.busy || self.exporting {
            return;
        }
        let Some(target_slot) = self.inactive_tabs.remove(&target_id) else {
            return;
        };
        self.reset_transient_interaction();
        let previous_id = self.active_tab_id;
        let previous_slot = self.take_active_as_slot(target_slot);
        self.inactive_tabs.insert(previous_id, previous_slot);
        self.active_tab_id = target_id;
        self.sync_selection();
        self.update_dirty();
        if !self.background_launch {
            self.start_waveforms();
        }
    }

    pub(super) fn new_tab(&mut self) {
        if self.busy || self.exporting {
            return;
        }
        self.next_tab_id += 1;
        let id = self.next_tab_id;
        self.tab_order.push(id);
        self.inactive_tabs.insert(id, TabSlot::empty());
        self.switch_to_tab(id);
    }

    pub(super) fn close_tab(&mut self, tab_id: u64) {
        if self.tab_order.len() <= 1 {
            return;
        }
        if tab_id == self.active_tab_id && (self.busy || self.exporting) {
            return;
        }
        let is_dirty = if tab_id == self.active_tab_id {
            self.dirty()
        } else {
            self.inactive_tabs
                .get(&tab_id)
                .is_some_and(|slot| slot.dirty_cache)
        };
        if is_dirty
            && !platform_windows::confirm(
                self.owner,
                "Discard unsaved changes in this tab?",
                "Close tab",
            )
        {
            return;
        }
        let Some(pos) = self.tab_order.iter().position(|&id| id == tab_id) else {
            return;
        };
        if tab_id == self.active_tab_id {
            let neighbor = if pos > 0 {
                self.tab_order[pos - 1]
            } else {
                self.tab_order[pos + 1]
            };
            self.switch_to_tab(neighbor);
        }
        self.tab_order.retain(|&id| id != tab_id);
        if let Some(mut removed) = self.inactive_tabs.remove(&tab_id) {
            removed.highlight.clear();
        }
    }

    pub(super) fn spawn_incoming_clip_tab(&mut self, request: crate::startup::IncomingClipRequest) {
        let Some(tools) = self.tools.clone() else {
            self.pending_incoming.push(request);
            return;
        };
        self.incoming_tab_jobs += 1;
        let tx = self.tx.clone();
        let cancel = self.inbox_stop.clone();
        self.jobs.push(std::thread::spawn(move || {
            let result = (|| -> media_engine::Result<PreparedTab> {
                let source = tools.probe(&request.path, SourceId(1), &cancel)?;
                let mut metadata = ProjectMetadata::default();
                let scale = (16384.0 / source.display_width.max(source.display_height)).min(1.0);
                metadata.output.width = ((source.display_width * scale).round() as u32)
                    .max(2)
                    .next_multiple_of(2);
                metadata.output.height = ((source.display_height * scale).round() as u32)
                    .max(2)
                    .next_multiple_of(2);
                metadata.output.rate = if source.rate.fps() <= 240.0 {
                    source.rate
                } else {
                    editor_core::FrameRate::new(60, 1).unwrap()
                };
                metadata.sources.push(source.clone());

                let mut editor = Editor::with_metadata(Timeline::default(), metadata)?;
                let mut active_highlight = None;
                let mut message = String::new();

                if request.add_to_timeline {
                    editor.apply(Command::Append {
                        sections: vec![Clip {
                            id: ClipId(0),
                            source: source.id,
                            source_in: 0.0,
                            source_out: source.duration,
                            timeline_start: 0.0,
                        }],
                    })?;
                    if request.suggest_highlight {
                        if source.duration < 15.0 {
                            message = "Section is too short for a highlight suggestion".into();
                        } else {
                            let options = media_engine::HighlightOptions {
                                range_start: 0.0,
                                range_end: Some(source.duration),
                                audio_stream: 0,
                                low_priority: true,
                            };
                            match tools.suggest_highlight(&source, options, &cancel) {
                                Ok(report) => {
                                    if let Some(suggestion) = report.suggestion {
                                        let start = suggestion.start.clamp(0.0, source.duration);
                                        let end = suggestion.end.clamp(start, source.duration);
                                        if request.apply_suggestion {
                                            if let Some(clip) =
                                                editor.timeline().clips().first().cloned()
                                            {
                                                editor.apply(Command::TrimAnchored {
                                                    clip: clip.id,
                                                    start,
                                                    end,
                                                    source_duration: source.duration,
                                                    rate: source.rate,
                                                })?;
                                            }
                                        } else if let Some(clip) = editor.timeline().clips().first()
                                        {
                                            active_highlight = Some(highlight::ActiveHighlight {
                                                clip_id: clip.id,
                                                source_id: source.id,
                                                clip_in: clip.source_in,
                                                clip_out: clip.source_out,
                                                start,
                                                end,
                                                drag: None,
                                            });
                                        }
                                    } else {
                                        message = "No clear highlight found".into();
                                    }
                                }
                                Err(err) => {
                                    let text = err.to_string();
                                    if text != "Operation canceled" {
                                        message = format!("Highlight analysis failed: {text}");
                                    }
                                }
                            }
                        }
                    }
                }
                Ok(PreparedTab {
                    editor,
                    active_highlight,
                    message,
                })
            })()
            .map_err(|e| e.to_string());
            let _ = tx.send(Event::IncomingTabReady(result));
        }));
    }

    pub(super) fn handle_incoming_tab_ready(&mut self, result: Result<PreparedTab, String>) {
        self.incoming_tab_jobs = self.incoming_tab_jobs.saturating_sub(1);
        match result {
            Ok(prepared) => {
                let slot = TabSlot::from_prepared(prepared);
                let active_is_blank = self.editor.metadata().sources.is_empty()
                    && self.editor.timeline().clips().is_empty()
                    && self.path.is_none()
                    && !self.dirty()
                    && !self.busy;
                if active_is_blank {
                    self.reset_transient_interaction();
                    let _ = self.take_active_as_slot(slot);
                    self.sync_selection();
                    self.update_dirty();
                    if !self.background_launch {
                        self.start_waveforms();
                    }
                } else {
                    self.next_tab_id += 1;
                    let id = self.next_tab_id;
                    self.tab_order.push(id);
                    self.inactive_tabs.insert(id, slot);
                }
            }
            Err(error) => {
                if error != "Operation canceled" {
                    self.message = format!("Quick-clip import failed: {error}");
                }
            }
        }
    }

    pub(super) fn tab_bar(&mut self, ctx: &egui::Context) {
        if self.tab_order.len() <= 1 {
            return;
        }
        let mut switch_to = None;
        let mut close_id = None;
        let mut add_new = false;
        let tab_ids = self.tab_order.clone();
        egui::TopBottomPanel::top("tabs")
            .frame(
                egui::Frame::new()
                    .fill(theme::RAIL)
                    .inner_margin(egui::Margin::symmetric(8, 3)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    egui::ScrollArea::horizontal()
                        .id_salt("tab-strip")
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            for tab_id in tab_ids {
                                let is_active = tab_id == self.active_tab_id;
                                let (title, dirty, has_suggestion) = if is_active {
                                    (
                                        tab_label(self.path.as_ref(), self.editor.metadata()),
                                        self.dirty(),
                                        self.highlight.active.is_some(),
                                    )
                                } else if let Some(slot) = self.inactive_tabs.get(&tab_id) {
                                    (
                                        tab_label(slot.path.as_ref(), slot.editor.metadata()),
                                        slot.dirty_cache,
                                        slot.highlight.active.is_some(),
                                    )
                                } else {
                                    continue;
                                };
                                let fill = if is_active {
                                    theme::SURFACE
                                } else {
                                    theme::PANEL
                                };
                                let stroke = Stroke::new(
                                    1.0,
                                    if is_active {
                                        theme::BORDER_STRONG
                                    } else {
                                        theme::BORDER
                                    },
                                );
                                egui::Frame::new()
                                    .fill(fill)
                                    .stroke(stroke)
                                    .corner_radius(egui::CornerRadius::same(4))
                                    .inner_margin(egui::Margin::symmetric(8, 3))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 6.0;
                                            let label_text = format!(
                                                "{title}{}{}",
                                                if has_suggestion { " ★" } else { "" },
                                                if dirty { " •" } else { "" }
                                            );
                                            let tab_btn = ui
                                                .add_enabled(
                                                    is_active || (!self.busy && !self.exporting),
                                                    egui::Button::new(
                                                        egui::RichText::new(label_text)
                                                            .size(12.5)
                                                            .color(if is_active {
                                                                theme::TEXT
                                                            } else {
                                                                theme::SECONDARY
                                                            }),
                                                    )
                                                    .frame(false)
                                                    .truncate(),
                                                )
                                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                                            if tab_btn.clicked() && !is_active {
                                                switch_to = Some(tab_id);
                                            }
                                            let close_enabled =
                                                !is_active || (!self.busy && !self.exporting);
                                            let close_btn = ui
                                                .add_enabled(
                                                    close_enabled,
                                                    egui::Button::new(
                                                        egui::RichText::new("×")
                                                            .size(12.5)
                                                            .color(theme::SECONDARY),
                                                    )
                                                    .frame(false),
                                                )
                                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                .on_hover_text("Close tab");
                                            if close_btn.clicked() {
                                                close_id = Some(tab_id);
                                            }
                                        });
                                    });
                            }
                            if ui
                                .add_enabled(
                                    !self.busy && !self.exporting,
                                    egui::Button::new(
                                        egui::RichText::new("+").size(13.0).color(theme::SECONDARY),
                                    )
                                    .frame(false),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .on_hover_text("New tab")
                                .clicked()
                            {
                                add_new = true;
                            }
                        });
                });
            });
        if let Some(id) = switch_to {
            self.switch_to_tab(id);
        }
        if let Some(id) = close_id {
            self.close_tab(id);
        }
        if add_new {
            self.new_tab();
        }
    }

    pub(super) fn tab_summaries(&self) -> Vec<serde_json::Value> {
        self.tab_order
            .iter()
            .filter_map(|&id| {
                let (clips, active_highlight, can_undo) = if id == self.active_tab_id {
                    (
                        self.editor.timeline().clips(),
                        self.highlight.active.as_ref(),
                        self.editor.can_undo(),
                    )
                } else {
                    let slot = self.inactive_tabs.get(&id)?;
                    (
                        slot.editor.timeline().clips(),
                        slot.highlight.active.as_ref(),
                        slot.editor.can_undo(),
                    )
                };
                Some(serde_json::json!({
                    "id": id,
                    "active": id == self.active_tab_id,
                    "canUndo": can_undo,
                    "clips": clips.iter().map(|c| serde_json::json!({
                        "timelineStart": c.timeline_start,
                        "sourceIn": c.source_in,
                        "sourceOut": c.source_out,
                    })).collect::<Vec<_>>(),
                    "activeHighlight": active_highlight.map(|h| serde_json::json!({
                        "start": h.start,
                        "end": h.end,
                    })),
                }))
            })
            .collect()
    }
}
