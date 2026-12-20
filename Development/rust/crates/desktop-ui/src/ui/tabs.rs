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
        let playhead = prepared
            .active_highlight
            .as_ref()
            .and_then(|hl| {
                prepared
                    .editor
                    .timeline()
                    .clips()
                    .iter()
                    .find(|c| c.id == hl.clip_id)
                    .map(|c| c.timeline_start + (hl.start() - c.source_in).max(0.0))
            })
            .unwrap_or(0.0);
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
            playhead,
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
    if let Some(title) = metadata.title.as_deref().map(str::trim)
        && !title.is_empty()
    {
        return title.to_owned();
    }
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
        self.editing_title = None;
        self.title_focus_pending = false;
        self.message_expires_at = None;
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
            let request = request;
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
                                instant_replay: true,
                            };
                            match tools.suggest_highlight(&source, options, &cancel) {
                                Ok(report) => {
                                    if let Some(ref suggestion) = report.suggestion {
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
                                            active_highlight =
                                                highlight::ActiveHighlight::from_report(
                                                    clip.id,
                                                    source.id,
                                                    clip.source_in,
                                                    clip.source_out,
                                                    &report,
                                                );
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
            let _ = tx.send(Event::IncomingTabReady(result, request));
        }));
    }

    pub(super) fn handle_incoming_tab_ready(
        &mut self,
        result: Result<PreparedTab, String>,
        request: &crate::startup::IncomingClipRequest,
    ) {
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
                    if self.verification.is_none() && self.editor.metadata().sources.len() == 1 {
                        self.left_collapsed = true;
                    }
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
                    // "Open with" shows the new tab; Quick Clip keeps the current one.
                    if request.activate {
                        if self.busy || self.exporting {
                            self.pending_tab_switch = Some(id);
                        } else {
                            self.switch_to_tab(id);
                        }
                    }
                }
            }
            Err(error) if error == "Operation canceled" => {}
            Err(error) => {
                if request.activate {
                    let name = request.path.file_name().map_or_else(
                        || request.path.display().to_string(),
                        |n| n.to_string_lossy().into_owned(),
                    );
                    self.set_message(format!("{name} could not be opened: {error}"));
                } else {
                    self.set_message(format!("Quick-clip import failed: {error}"));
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
                    .fill(theme::CANVAS)
                    .inner_margin(egui::Margin {
                        left: 10,
                        right: 10,
                        top: 5,
                        bottom: 2,
                    }),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    egui::ScrollArea::horizontal()
                        .id_salt("tab-strip")
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            let ppp = ui.pixels_per_point();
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
                                let tab_enabled = is_active || (!self.busy && !self.exporting);
                                let close_enabled = !is_active || (!self.busy && !self.exporting);
                                let galley = egui::WidgetText::from(title.as_str()).into_galley(
                                    ui,
                                    Some(egui::TextWrapMode::Truncate),
                                    170.0,
                                    egui::TextStyle::Small,
                                );
                                let lead_w = if has_suggestion { 14.0 } else { 0.0 };
                                let dot_w = if dirty { 10.0 } else { 0.0 };
                                let tab_w = (10.0 + lead_w + galley.size().x + dot_w + 26.0)
                                    .clamp(88.0, 224.0);
                                let (rect, resp) =
                                    ui.allocate_exact_size(Vec2::new(tab_w, 27.0), Sense::click());
                                let close_rect = Rect::from_center_size(
                                    Pos2::new(rect.right() - 13.0, rect.center().y),
                                    Vec2::splat(17.0),
                                );
                                let close_resp = ui
                                    .interact(
                                        close_rect,
                                        ui.id().with(("tab-close", tab_id)),
                                        Sense::click(),
                                    )
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .on_hover_text("Close tab");
                                let hover_t = ui.ctx().animate_bool_with_time(
                                    ui.id().with(("tab-h", tab_id)),
                                    !is_active && tab_enabled && resp.hovered(),
                                    0.12,
                                );
                                let close_h = ui.ctx().animate_bool_with_time(
                                    ui.id().with(("tab-ch", tab_id)),
                                    close_enabled && close_resp.hovered(),
                                    0.11,
                                );
                                let painter = ui.painter();
                                let fill = if is_active {
                                    theme::SURFACE
                                } else {
                                    theme::lerp_color(theme::PANEL, theme::HOVER, hover_t * 0.75)
                                };
                                let border = if is_active {
                                    theme::BORDER_STRONG
                                } else {
                                    theme::lerp_color(
                                        theme::BORDER,
                                        theme::BORDER_STRONG,
                                        hover_t * 0.7,
                                    )
                                };
                                painter.rect(
                                    rect,
                                    8.0,
                                    fill,
                                    Stroke::new(1.0, border),
                                    egui::StrokeKind::Inside,
                                );
                                if is_active {
                                    theme::paint_top_specular(painter, rect, 8.0);
                                    // Crisp cobalt active bar along bottom-center.
                                    painter.line_segment(
                                        [
                                            Pos2::new(rect.left() + 10.0, rect.bottom() - 1.0),
                                            Pos2::new(rect.right() - 10.0, rect.bottom() - 1.0),
                                        ],
                                        Stroke::new(1.5, theme::ACCENT),
                                    );
                                }
                                let mut cursor_x = rect.left() + 9.0;
                                if has_suggestion {
                                    icons::paint(
                                        painter,
                                        Pos2::new(cursor_x + 4.5, rect.center().y),
                                        10.0,
                                        icons::Icon::Sparkle,
                                        theme::SUGGEST,
                                    );
                                    cursor_x += 14.0;
                                }
                                let fg = if is_active {
                                    theme::TEXT
                                } else {
                                    theme::lerp_color(theme::SECONDARY, theme::TEXT, hover_t)
                                };
                                let ink = if galley.mesh_bounds.is_positive() {
                                    galley.mesh_bounds
                                } else {
                                    galley.rect
                                };
                                let origin = Pos2::new(
                                    (cursor_x * ppp).round() / ppp,
                                    ((rect.center().y - ink.center().y) * ppp).round() / ppp,
                                );
                                let gw = galley.size().x;
                                painter
                                    .with_clip_rect(Rect::from_min_max(
                                        Pos2::new(rect.left() + 4.0, rect.top()),
                                        Pos2::new(close_rect.left() - 2.0, rect.bottom()),
                                    ))
                                    .galley(origin, galley, fg);
                                if dirty {
                                    let dot_x = (cursor_x + gw + 6.0).min(close_rect.left() - 5.0);
                                    painter.circle_filled(
                                        Pos2::new(dot_x, rect.center().y),
                                        2.5,
                                        if is_active {
                                            theme::ACCENT_SOFT
                                        } else {
                                            theme::MUTED
                                        },
                                    );
                                }
                                if close_h > 0.01 {
                                    painter.rect_filled(
                                        close_rect,
                                        5.0,
                                        theme::HOVER.gamma_multiply(close_h),
                                    );
                                }
                                let close_fg = if !close_enabled {
                                    theme::MUTED.gamma_multiply(0.5)
                                } else {
                                    theme::lerp_color(theme::MUTED, theme::TEXT, close_h)
                                };
                                icons::paint(
                                    painter,
                                    close_rect.center(),
                                    9.0,
                                    icons::Icon::Close,
                                    close_fg,
                                );
                                // Middle-click anywhere on a tab closes it, as in browsers.
                                let middle_clicked =
                                    resp.middle_clicked() || close_resp.middle_clicked();
                                if (close_resp.clicked() || middle_clicked) && close_enabled {
                                    close_id = Some(tab_id);
                                } else if resp
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .clicked()
                                    && !is_active
                                    && tab_enabled
                                {
                                    switch_to = Some(tab_id);
                                }
                            }
                            if ui
                                .add_enabled_ui(!self.busy && !self.exporting, |ui| {
                                    theme::icon_button(
                                        ui,
                                        icons::Icon::Plus,
                                        "New tab",
                                        theme::ButtonTone::Ghost,
                                        26.0,
                                    )
                                })
                                .inner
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
                        "start": h.start(),
                        "end": h.end(),
                        "count": h.items.len(),
                    })),
                }))
            })
            .collect()
    }
}
