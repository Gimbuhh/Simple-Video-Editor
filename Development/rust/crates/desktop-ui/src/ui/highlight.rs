use super::*;

pub(super) struct PendingHighlight {
    pub job_id: u64,
    pub clip_id: ClipId,
    pub cancel: Cancel,
    pub auto_apply: bool,
    pub started_at: Instant,
}

#[derive(Clone, Debug)]
pub(super) struct HighlightRange {
    pub orig_start: f64,
    pub orig_end: f64,
    pub start: f64,
    pub end: f64,
}

impl HighlightRange {
    pub fn is_adjusted(&self) -> bool {
        (self.start - self.orig_start).abs() > 1e-3 || (self.end - self.orig_end).abs() > 1e-3
    }
}

#[derive(Clone, Debug)]
pub(super) struct ActiveHighlight {
    pub clip_id: ClipId,
    pub source_id: SourceId,
    pub clip_in: f64,
    pub clip_out: f64,
    pub items: Vec<HighlightRange>,
    pub selected: usize,
    pub activity_curve: Arc<[u8]>,
    pub drag: Option<u8>, // 1 = start boundary, 2 = end boundary
}

impl ActiveHighlight {
    pub fn from_report(
        clip_id: ClipId,
        source_id: SourceId,
        clip_in: f64,
        clip_out: f64,
        report: &media_engine::HighlightReport,
    ) -> Option<Self> {
        let mut raw = if report.suggestions.is_empty() {
            report.suggestion.clone().into_iter().collect::<Vec<_>>()
        } else {
            report.suggestions.clone()
        };
        if raw.is_empty() {
            return None;
        }
        raw.sort_by(|a, b| a.start.total_cmp(&b.start));
        let mut items = Vec::with_capacity(raw.len());
        let mut selected = 0_usize;
        let primary = report.suggestion.as_ref();
        for s in raw {
            let start = s.start.clamp(clip_in, clip_out);
            let end = s.end.clamp(start, clip_out);
            if end - start <= 1e-3 {
                continue;
            }
            if let Some(p) = primary
                && (p.start - s.start).abs() < 1e-3
                && (p.end - s.end).abs() < 1e-3
            {
                selected = items.len();
            }
            items.push(HighlightRange {
                orig_start: start,
                orig_end: end,
                start,
                end,
            });
        }
        if items.is_empty() {
            return None;
        }
        selected = selected.min(items.len() - 1);
        Some(Self {
            clip_id,
            source_id,
            clip_in,
            clip_out,
            items,
            selected,
            activity_curve: Arc::from(report.activity_curve.as_slice()),
            drag: None,
        })
    }

    pub fn current(&self) -> &HighlightRange {
        &self.items[self.selected.min(self.items.len() - 1)]
    }

    pub fn current_mut(&mut self) -> &mut HighlightRange {
        let idx = self.selected.min(self.items.len() - 1);
        &mut self.items[idx]
    }

    /// Removes a single highlight by index, keeping `selected` pointed at the
    /// same highlight when removing another item, or advancing to a neighbor
    /// when removing the active one. Returns `None` if `index` is out of range,
    /// `Some((remaining > 0, removed_selected))` otherwise.
    pub fn remove_at(&mut self, index: usize) -> Option<(bool, bool)> {
        if index >= self.items.len() {
            return None;
        }
        let removed_selected = index == self.selected;
        self.items.remove(index);
        if self.items.is_empty() {
            self.selected = 0;
            self.drag = None;
            return Some((false, removed_selected));
        }
        if index < self.selected {
            self.selected -= 1;
        } else if self.selected >= self.items.len() {
            self.selected = self.items.len() - 1;
        }
        if removed_selected {
            self.drag = None;
        }
        Some((true, removed_selected))
    }

    pub fn start(&self) -> f64 {
        self.current().start
    }

    pub fn end(&self) -> f64 {
        self.current().end
    }
}

#[derive(Default)]
pub(super) struct HighlightState {
    pub pending: Option<PendingHighlight>,
    pub active: Option<ActiveHighlight>,
    pub preview_end: Option<f64>,
    pub next_job: u64,
    pub undo_stack: Vec<Option<ActiveHighlight>>,
    pub redo_stack: Vec<Option<ActiveHighlight>>,
}

impl HighlightState {
    const MAX_HISTORY: usize = 32;

    pub fn cancel_pending(&mut self) {
        if let Some(pending) = self.pending.take() {
            pending.cancel.store(true, Ordering::Release);
        }
    }

    pub fn clear_history(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
    }

    pub fn push_undo(&mut self) {
        let mut snapshot = self.active.clone();
        if let Some(active) = &mut snapshot {
            active.drag = None;
        }
        self.undo_stack.push(snapshot);
        if self.undo_stack.len() > Self::MAX_HISTORY {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        let Some(previous) = self.undo_stack.pop() else {
            return false;
        };
        let mut current = self.active.take();
        if let Some(active) = &mut current {
            active.drag = None;
        }
        self.redo_stack.push(current);
        if self.redo_stack.len() > Self::MAX_HISTORY {
            self.redo_stack.remove(0);
        }
        self.active = previous;
        self.preview_end = None;
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            return false;
        };
        let mut current = self.active.take();
        if let Some(active) = &mut current {
            active.drag = None;
        }
        self.undo_stack.push(current);
        if self.undo_stack.len() > Self::MAX_HISTORY {
            self.undo_stack.remove(0);
        }
        self.active = next;
        self.preview_end = None;
        true
    }

    pub fn clear(&mut self) {
        self.cancel_pending();
        self.active = None;
        self.preview_end = None;
        self.clear_history();
    }
}

fn centered_mono_label(
    ui: &mut egui::Ui,
    text: String,
    size: f32,
    color: Color32,
    height: f32,
) -> egui::Response {
    let font = FontId::monospace(size);
    let galley = ui.painter().layout_no_wrap(text, font.clone(), color);
    let cap_y = theme::cap_center_y(ui, font);
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(galley.size().x.ceil(), height), Sense::hover());
    if ui.is_rect_visible(rect) {
        let ppp = ui.pixels_per_point();
        let pos = Pos2::new(
            (rect.left() * ppp).round() / ppp,
            ((rect.center().y - cap_y) * ppp).round() / ppp,
        );
        ui.painter().galley(pos, galley, color);
    }
    response
}

impl EditorApp {
    pub(super) fn highlight_target_clip(&self) -> Option<Clip> {
        if self.library_preview || self.selected_audio.is_some() {
            return None;
        }
        let clips = self.editor.timeline().clips();
        if let Some(selected) = self.selected
            && let Some(clip) = clips.iter().find(|c| c.id == selected)
        {
            return Some(clip.clone());
        }
        if clips.len() == 1 {
            return clips.first().cloned();
        }
        None
    }

    pub(super) fn can_suggest_highlight(&self) -> bool {
        !self.busy
            && self.tools.is_some()
            && self
                .highlight_target_clip()
                .is_some_and(|c| c.duration() >= 15.0)
    }

    pub(super) fn request_highlight(
        &mut self,
        clip_id: ClipId,
        low_priority: bool,
        auto_apply: bool,
        instant_replay: bool,
    ) {
        let Some(tools) = self.tools.clone() else {
            return;
        };
        let Some(clip) = self
            .editor
            .timeline()
            .clips()
            .iter()
            .find(|c| c.id == clip_id)
            .cloned()
        else {
            return;
        };
        let Some(source) = self
            .editor
            .metadata()
            .sources
            .iter()
            .find(|s| s.id == clip.source)
            .cloned()
        else {
            return;
        };
        if clip.duration() < 15.0 {
            self.set_transient_message("Section is too short for a highlight suggestion", 4.0);
            return;
        }

        let audio_stream = self
            .editor
            .metadata()
            .adjustments
            .get(&clip.id)
            .and_then(|adj| adj.stream)
            .and_then(|idx| source.audio.iter().position(|s| s.index == idx))
            .unwrap_or(0);

        self.highlight.clear();
        self.highlight.next_job = self.highlight.next_job.wrapping_add(1);
        let job_id = self.highlight.next_job;
        let cancel = uncancelled();
        self.highlight.pending = Some(PendingHighlight {
            job_id,
            clip_id: clip.id,
            cancel: cancel.clone(),
            auto_apply,
            started_at: Instant::now(),
        });

        let tx = self.tx.clone();
        let options = media_engine::HighlightOptions {
            range_start: clip.source_in,
            range_end: Some(clip.source_out),
            audio_stream,
            low_priority,
            instant_replay,
        };
        self.jobs.push(std::thread::spawn(move || {
            let result = tools
                .suggest_highlight(&source, options, &cancel)
                .map_err(|e| e.to_string());
            let _ = tx.send(Event::Highlight {
                job_id,
                clip_id: clip.id,
                source_id: source.id,
                clip_in: clip.source_in,
                clip_out: clip.source_out,
                result,
            });
        }));
    }

    pub(super) fn handle_highlight_event(
        &mut self,
        job_id: u64,
        clip_id: ClipId,
        source_id: SourceId,
        clip_in: f64,
        clip_out: f64,
        result: Result<media_engine::HighlightReport, String>,
    ) {
        let Some(pending) = self.highlight.pending.as_ref() else {
            return;
        };
        if pending.job_id != job_id {
            return;
        }
        let auto_apply = pending.auto_apply;
        self.highlight.pending = None;

        // Verify the target section still matches what was analyzed.
        let still_valid = self.editor.timeline().clips().iter().any(|c| {
            c.id == clip_id
                && c.source == source_id
                && (c.source_in - clip_in).abs() < 1e-6
                && (c.source_out - clip_out).abs() < 1e-6
        });
        if !still_valid {
            return;
        }

        match result {
            Ok(report) => {
                if let Some(active) =
                    ActiveHighlight::from_report(clip_id, source_id, clip_in, clip_out, &report)
                {
                    let start = active.start();
                    let end = active.end();
                    let count = active.items.len();
                    let selected_num = active.selected + 1;
                    self.highlight.active = Some(active);
                    self.selected_audio = None;
                    self.selected = Some(clip_id);
                    self.library_preview = false;
                    if auto_apply {
                        self.accept_highlight();
                    } else {
                        self.clear_message();
                        if let Some(clip) = self
                            .editor
                            .timeline()
                            .clips()
                            .iter()
                            .find(|c| c.id == clip_id)
                        {
                            let tl_start = clip.timeline_start + (start - clip.source_in).max(0.0);
                            if self.background_launch {
                                self.playhead = tl_start;
                                self.request_key.clear();
                            } else if !self.playing {
                                self.seek(tl_start);
                            }
                        }
                        let dur = (end - start).max(0.0);
                        if count > 1 {
                            self.show_toast(format!(
                                "{count} highlights found · showing #{selected_num} ({dur:.1}s) · Space to preview"
                            ));
                        } else {
                            self.show_toast(format!(
                                "Highlight ready: {} – {} ({dur:.1}s) · Space to preview",
                                time(start),
                                time(end),
                            ));
                        }
                    }
                } else {
                    self.set_transient_message("No clear highlight found", 4.0);
                    self.show_toast("No clear highlight found in this section".into());
                }
            }
            Err(err) => {
                if err != "Operation canceled" {
                    self.set_message(format!("Highlight analysis failed: {err}"));
                }
            }
        }
    }

    pub(super) fn seek_to_active_highlight(&mut self) {
        let Some((clip_id, start)) = self
            .highlight
            .active
            .as_ref()
            .map(|active| (active.clip_id, active.start()))
        else {
            return;
        };
        self.highlight.preview_end = None;
        self.playing = false;
        self.library_preview = false;
        self.selected_audio = None;
        self.selected = Some(clip_id);
        if let Some(clip) = self
            .editor
            .timeline()
            .clips()
            .iter()
            .find(|c| c.id == clip_id)
        {
            let tl_start = clip.timeline_start + (start - clip.source_in).max(0.0);
            self.seek(tl_start);
        }
    }

    pub(super) fn select_highlight_index(&mut self, index: usize) {
        let Some(active) = self.highlight.active.as_mut() else {
            return;
        };
        if index >= active.items.len() {
            return;
        }
        active.selected = index;
        active.drag = None;
        self.seek_to_active_highlight();
    }

    pub(super) fn sync_highlight_validity(&mut self) {
        let clips = self.editor.timeline().clips();
        let clip_matches = |active: &ActiveHighlight| {
            clips.iter().any(|c| {
                c.id == active.clip_id
                    && c.source == active.source_id
                    && (c.source_in - active.clip_in).abs() < 1e-6
                    && (c.source_out - active.clip_out).abs() < 1e-6
            })
        };
        if let Some(active) = &self.highlight.active
            && !clip_matches(active)
        {
            self.highlight.active = None;
            self.highlight.preview_end = None;
            self.highlight.clear_history();
        }
        if self
            .highlight
            .undo_stack
            .iter()
            .chain(self.highlight.redo_stack.iter())
            .flatten()
            .any(|active| !clip_matches(active))
        {
            self.highlight.clear_history();
        }
        if let Some(pending) = &self.highlight.pending
            && !clips.iter().any(|c| c.id == pending.clip_id)
        {
            self.highlight.cancel_pending();
        }
    }

    pub(super) fn preview_highlight(&mut self) {
        let Some(active) = self.highlight.active.clone() else {
            return;
        };
        let Some(clip) = self
            .editor
            .timeline()
            .clips()
            .iter()
            .find(|c| c.id == active.clip_id)
            .cloned()
        else {
            return;
        };
        let tl_start = clip.timeline_start + (active.start() - clip.source_in).max(0.0);
        let tl_end = clip.timeline_start + (active.end() - clip.source_in).max(0.0);
        self.library_preview = false;
        self.selected_audio = None;
        self.selected = Some(clip.id);
        self.playing = false;
        self.scrub = None;
        self.highlight.preview_end = Some(tl_end);
        self.finish_seek(tl_start, true, None);
    }

    pub(super) fn accept_highlight(&mut self) {
        let Some(active) = self.highlight.active.take() else {
            return;
        };
        self.highlight.preview_end = None;
        self.highlight.clear_history();
        let Some(clip) = self
            .editor
            .timeline()
            .clips()
            .iter()
            .find(|c| c.id == active.clip_id)
            .cloned()
        else {
            return;
        };
        let Some(source) = self
            .editor
            .metadata()
            .sources
            .iter()
            .find(|s| s.id == clip.source)
            .cloned()
        else {
            return;
        };
        let start = active.start();
        let end = active.end();
        self.apply(Command::TrimAnchored {
            clip: clip.id,
            start,
            end,
            source_duration: source.duration,
            rate: source.rate,
        });
        if let Some(updated) = self
            .editor
            .timeline()
            .clips()
            .iter()
            .find(|c| c.id == clip.id)
            .cloned()
        {
            self.selected_audio = None;
            self.selected = Some(updated.id);
            self.library_preview = false;
            if self.playhead < updated.timeline_start || self.playhead >= updated.timeline_end() {
                self.seek(updated.timeline_start);
            }
        }
        let trimmed_dur = (end - start).max(0.0);
        self.clear_message();
        self.show_toast(format!(
            "Trimmed to highlight ({trimmed_dur:.1}s) · Ctrl+Z to undo"
        ));
    }

    pub(super) fn accept_all_highlights(&mut self) {
        let Some(active) = self.highlight.active.take() else {
            return;
        };
        self.highlight.preview_end = None;
        self.highlight.clear_history();
        if active.items.len() <= 1 {
            self.highlight.active = Some(active);
            self.accept_highlight();
            return;
        }
        let Some(clip) = self
            .editor
            .timeline()
            .clips()
            .iter()
            .find(|c| c.id == active.clip_id)
            .cloned()
        else {
            return;
        };
        let Some(source) = self
            .editor
            .metadata()
            .sources
            .iter()
            .find(|s| s.id == clip.source)
            .cloned()
        else {
            return;
        };
        let frame_step = source.rate.frame_seconds().max(1.0 / 240.0);
        let mut ranges: Vec<(f64, f64)> = active
            .items
            .iter()
            .map(|item| {
                let s = item.start.clamp(clip.source_in, clip.source_out);
                let e = item.end.clamp(s, clip.source_out);
                (s, e)
            })
            .filter(|(s, e)| *e - *s >= frame_step)
            .collect();
        ranges.sort_by(|a, b| a.0.total_cmp(&b.0));
        if ranges.len() <= 1 {
            self.highlight.active = Some(active);
            self.accept_highlight();
            return;
        }

        let mut next_id = self
            .editor
            .timeline()
            .clips()
            .iter()
            .map(|c| c.id.0)
            .chain(
                self.editor
                    .metadata()
                    .audio_items
                    .iter()
                    .map(|a| a.clip.id.0),
            )
            .max()
            .unwrap_or(0)
            + 1;

        let inherited = self.editor.metadata().adjustments.get(&clip.id).cloned();
        let mut new_metadata = self.editor.metadata().clone();
        new_metadata.view = self.current_view();

        let mut new_clips = Vec::with_capacity(self.editor.timeline().clips().len() + ranges.len());
        let mut created_ids = Vec::with_capacity(ranges.len());
        for existing in self.editor.timeline().clips() {
            if existing.id != clip.id {
                new_clips.push(existing.clone());
                continue;
            }
            let mut cursor = clip.timeline_start;
            for (idx, &(s, e)) in ranges.iter().enumerate() {
                let id = if idx == 0 {
                    clip.id
                } else {
                    let allocated = ClipId(next_id);
                    next_id += 1;
                    allocated
                };
                if let Some(adj) = &inherited {
                    let mut copy = adj.clone();
                    let dur = (e - s).max(0.0);
                    copy.fade_in = copy.fade_in.min(dur);
                    copy.fade_out = copy.fade_out.min(dur);
                    new_metadata.adjustments.insert(id, copy);
                }
                new_clips.push(Clip {
                    id,
                    source: clip.source,
                    source_in: s,
                    source_out: e,
                    timeline_start: cursor,
                });
                created_ids.push(id);
                cursor += (e - s).max(0.0);
            }
        }
        let keep_count = created_ids.len();
        let result = self.editor.apply_checked(
            Command::Replace { clips: new_clips },
            new_metadata,
            |timeline, metadata| {
                let active_ids: std::collections::BTreeSet<_> =
                    timeline.clips().iter().map(|c| c.id).collect();
                metadata.adjustments.retain(|id, _| active_ids.contains(id));
                SavedProject {
                    version: metadata.schema_version(),
                    application_version: env!("CARGO_PKG_VERSION").into(),
                    clips: timeline.clips().to_vec(),
                    metadata: metadata.clone(),
                }
                .validate()
                .map_err(|_| {
                    editor_core::EditError(
                        "Keeping highlights produced invalid clip or metadata settings",
                    )
                })
            },
        );
        match result {
            Ok(()) => {
                self.playing = false;
                self.selected_audio = None;
                self.selected = created_ids.first().copied();
                self.library_preview = false;
                self.fit_timeline = true;
                self.sync_selection();
                self.update_dirty();
                self.request_key.clear();
                self.seek(clip.timeline_start);
                self.clear_message();
                self.show_toast(format!(
                    "Kept {keep_count} highlight clips · Ctrl+Z to undo"
                ));
            }
            Err(err) => {
                self.fail(format!("Could not keep highlights: {err}"));
            }
        }
    }

    pub(super) fn dismiss_highlight(&mut self) {
        if self.highlight.active.is_some() {
            self.highlight.push_undo();
            self.highlight.active = None;
            self.highlight.preview_end = None;
        } else {
            self.highlight.cancel_pending();
        }
    }

    pub(super) fn dismiss_highlight_at(&mut self, index: usize) {
        if self
            .highlight
            .active
            .as_ref()
            .is_none_or(|active| index >= active.items.len())
        {
            return;
        }
        self.highlight.push_undo();
        let Some((still_has_items, removed_selected)) = self
            .highlight
            .active
            .as_mut()
            .and_then(|active| active.remove_at(index))
        else {
            return;
        };
        if !still_has_items {
            self.highlight.active = None;
            self.highlight.preview_end = None;
            return;
        }
        if removed_selected {
            self.seek_to_active_highlight();
        }
    }

    pub(super) fn highlight_toolbar_controls(&mut self, ui: &mut egui::Ui) {
        self.controls.remove("suggest-highlight");
        self.controls.remove("highlight-cancel");
        self.controls.remove("highlight-preview");
        self.controls.remove("highlight-accept");
        self.controls.remove("highlight-keep-all");
        self.controls.remove("highlight-skip");
        self.controls.remove("highlight-dismiss");

        if self.highlight.pending.is_some() {
            ui.add_space(4.0);
            egui::Frame::new()
                .fill(theme::SUGGEST_SURFACE)
                .stroke(Stroke::new(1.0, theme::SUGGEST.gamma_multiply(0.45)))
                .corner_radius(egui::CornerRadius::same(7))
                .inner_margin(egui::Margin::symmetric(8, 3))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        ui.spinner();
                        ui.label(
                            egui::RichText::new("Finding highlights…")
                                .size(12.2)
                                .color(theme::SUGGEST_TEXT),
                        );
                    });
                });
            let cancel = theme::studio_button(
                ui,
                theme::ButtonTone::Ghost,
                None,
                None,
                "Cancel",
                Vec2::new(56.0, 26.0),
                26.0,
            );
            self.controls.insert("highlight-cancel", cancel.rect);
            if cancel.clicked() {
                self.highlight.cancel_pending();
            }
            return;
        }

        if let Some(active) = self.highlight.active.as_ref() {
            let cur = active.current();
            let count = active.items.len();
            let selected = active.selected;
            let adjusted = cur.is_adjusted();
            let dur = (cur.end - cur.start).max(0.0);
            let cur_start = cur.start;
            let cur_end = cur.end;
            let cur_orig_start = cur.orig_start;
            let cur_orig_end = cur.orig_end;
            let dur_text = if adjusted {
                format!("{dur:.1}s · Adjusted")
            } else {
                format!("{dur:.1}s")
            };
            let range_text = format!("{} – {}", time(cur_start), time(cur_end));
            let orig_range_text = format!("{} – {}", time(cur_orig_start), time(cur_orig_end));
            let dur_tip = if adjusted {
                format!("Adjusted: {range_text} (suggested: {orig_range_text})")
            } else {
                format!("{range_text} — drag the gold handles on the clip to adjust")
            };
            let border = if adjusted {
                theme::ACCENT.gamma_multiply(0.65)
            } else {
                theme::SUGGEST.gamma_multiply(0.60)
            };
            let fill = if adjusted {
                theme::SELECTED
            } else {
                theme::SUGGEST_SURFACE
            };
            let dur_color = if adjusted {
                theme::ACCENT_SOFT
            } else {
                theme::SUGGEST_TEXT
            };

            let mut do_prev = false;
            let mut do_next = false;
            let mut do_skip = false;
            let mut do_preview = false;
            let mut do_accept = false;
            let mut do_keep_all = false;
            let mut do_dismiss = false;

            ui.add_space(4.0);
            egui::Frame::new()
                .fill(fill)
                .stroke(Stroke::new(1.0, border))
                .corner_radius(egui::CornerRadius::same(8))
                .inner_margin(egui::Margin::symmetric(8, 2))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        let (spark_r, _) =
                            ui.allocate_exact_size(Vec2::splat(13.0), Sense::hover());
                        icons::paint(
                            ui.painter(),
                            spark_r.center(),
                            11.5,
                            icons::Icon::Sparkle,
                            theme::SUGGEST,
                        );
                        centered_mono_label(ui, dur_text, 11.8, dur_color, 21.0)
                            .on_hover_text(dur_tip);

                        if count > 1 {
                            if theme::studio_button(
                                ui,
                                theme::ButtonTone::Ghost,
                                None,
                                None,
                                "‹",
                                Vec2::new(20.0, 21.0),
                                21.0,
                            )
                            .on_hover_text("Previous highlight")
                            .clicked()
                            {
                                do_prev = true;
                            }
                            centered_mono_label(
                                ui,
                                format!("{}/{count}", selected + 1),
                                11.2,
                                theme::SECONDARY,
                                21.0,
                            )
                            .on_hover_text("Click any highlighted range on the clip to switch");
                            if theme::studio_button(
                                ui,
                                theme::ButtonTone::Ghost,
                                None,
                                None,
                                "›",
                                Vec2::new(20.0, 21.0),
                                21.0,
                            )
                            .on_hover_text("Next highlight")
                            .clicked()
                            {
                                do_next = true;
                            }
                            let skip = theme::studio_button(
                                ui,
                                theme::ButtonTone::Ghost,
                                None,
                                None,
                                "Skip",
                                Vec2::new(38.0, 21.0),
                                21.0,
                            )
                            .on_hover_text(format!(
                                "Dismiss highlight #{} (keeps the remaining {})",
                                selected + 1,
                                count - 1
                            ));
                            self.controls.insert("highlight-skip", skip.rect);
                            if skip.clicked() {
                                do_skip = true;
                            }
                        }

                        let preview = theme::studio_button(
                            ui,
                            theme::ButtonTone::Soft,
                            None,
                            None,
                            "Preview",
                            Vec2::new(58.0, 21.0),
                            21.0,
                        )
                        .on_hover_text(format!("Play selected highlight ({range_text})"));
                        self.controls.insert("highlight-preview", preview.rect);
                        if preview.clicked() {
                            do_preview = true;
                        }

                        let (accept_tone, accept_label) = if adjusted {
                            (theme::ButtonTone::Primary, "Apply")
                        } else {
                            (theme::ButtonTone::AmberSolid, "Accept")
                        };
                        let accept = theme::studio_button(
                            ui,
                            accept_tone,
                            None,
                            None,
                            accept_label,
                            Vec2::new(56.0, 21.0),
                            21.0,
                        )
                        .on_hover_text("Trim to this highlight (undoable with Ctrl+Z)");
                        self.controls.insert("highlight-accept", accept.rect);
                        if accept.clicked() {
                            do_accept = true;
                        }

                        if count > 1 {
                            let keep_all = theme::studio_button(
                                ui,
                                theme::ButtonTone::Soft,
                                None,
                                None,
                                &format!("Keep all ({count})"),
                                Vec2::new(82.0, 21.0),
                                21.0,
                            )
                            .on_hover_text(format!(
                                "Split into {count} separate timeline clips so you can export each one individually (undoable with Ctrl+Z)"
                            ));
                            self.controls.insert("highlight-keep-all", keep_all.rect);
                            if keep_all.clicked() {
                                do_keep_all = true;
                            }
                        }

                        let dismiss_tip = if count > 1 {
                            "Dismiss all suggestions (Esc)"
                        } else {
                            "Dismiss suggestion (Esc)"
                        };
                        let dismiss = theme::icon_button(
                            ui,
                            icons::Icon::Close,
                            dismiss_tip,
                            theme::ButtonTone::Ghost,
                            21.0,
                        );
                        self.controls.insert("highlight-dismiss", dismiss.rect);
                        if dismiss.clicked() {
                            do_dismiss = true;
                        }
                    });
                });

            if do_prev {
                let next = if selected == 0 {
                    count - 1
                } else {
                    selected - 1
                };
                self.select_highlight_index(next);
            } else if do_next {
                self.select_highlight_index((selected + 1) % count);
            } else if do_skip {
                self.dismiss_highlight_at(selected);
            } else if do_preview {
                self.preview_highlight();
            } else if do_accept {
                self.accept_highlight();
            } else if do_keep_all {
                self.accept_all_highlights();
            } else if do_dismiss {
                self.dismiss_highlight();
            }
            return;
        }

        if !self.timeline().clips().is_empty() {
            ui.add_space(4.0);
            let enabled = self.can_suggest_highlight();
            let suggest = ui
                .add_enabled_ui(enabled, |ui| {
                    theme::studio_button(
                        ui,
                        theme::ButtonTone::Amber,
                        Some(icons::Icon::Sparkle),
                        None,
                        "Suggest highlight",
                        Vec2::new(138.0, 27.0),
                        27.0,
                    )
                })
                .inner
                .on_hover_text("Analyze the selected section and propose highlight trim boundaries")
                .on_disabled_hover_text(
                    "Select a video section of at least 15 seconds to suggest highlights",
                );
            self.controls.insert("suggest-highlight", suggest.rect);
            if suggest.clicked()
                && let Some(clip) = self.highlight_target_clip()
            {
                self.request_highlight(clip.id, false, false, false);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint_highlight_overlay(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        clip: &Clip,
        source: Option<&MediaSource>,
        video: Rect,
        audio: Rect,
        separated: bool,
        visible: Rect,
        zoom: f32,
    ) -> bool {
        let linked = if separated { video } else { video.union(audio) };

        // Sweeping amber light shimmer across the clip while analyzing.
        if let Some(pending) = &self.highlight.pending
            && pending.clip_id == clip.id
        {
            let elapsed = pending.started_at.elapsed().as_secs_f32();
            let cycle = (elapsed * 0.95) % 1.35;
            let t = (cycle / 1.05).clamp(0.0, 1.0);
            let cp = painter.with_clip_rect(linked.intersect(visible));
            cp.rect_stroke(
                linked,
                7.0,
                Stroke::new(1.5, theme::SUGGEST.gamma_multiply(0.55)),
                egui::StrokeKind::Inside,
            );
            let band_w = (linked.width() * 0.28).clamp(56.0, 180.0);
            let sweep_x = linked.left() - band_w + t * (linked.width() + band_w * 2.0);
            let steps = 12;
            for step in 0..steps {
                let u = step as f32 / steps as f32;
                let bell = (u * std::f32::consts::PI).sin().powi(2);
                let x0 = sweep_x + u * band_w;
                let x1 = sweep_x + (step + 1) as f32 / steps as f32 * band_w;
                cp.rect_filled(
                    Rect::from_min_max(Pos2::new(x0, linked.top()), Pos2::new(x1, linked.bottom())),
                    0.0,
                    theme::SUGGEST.gamma_multiply(0.28 * bell),
                );
            }
            ui.ctx().request_repaint_after(Duration::from_millis(16));
            return false;
        }

        let Some(active) = self.highlight.active.clone() else {
            return false;
        };
        if active.clip_id != clip.id {
            return false;
        }
        let reveal_t =
            ui.ctx()
                .animate_bool_with_time(ui.id().with(("hl-reveal", clip.id.0)), true, 0.22);
        let cur = active.current();
        let prop_left = (video.left() + (cur.start - clip.source_in) as f32 * zoom)
            .clamp(video.left(), video.right());
        let prop_right = (video.left() + (cur.end - clip.source_in) as f32 * zoom)
            .clamp(prop_left + 2.0, video.right());
        let orig_left = (video.left() + (cur.orig_start - clip.source_in) as f32 * zoom)
            .clamp(video.left(), video.right());
        let orig_right = (video.left() + (cur.orig_end - clip.source_in) as f32 * zoom)
            .clamp(orig_left + 2.0, video.right());
        let start_adjusted = (cur.start - cur.orig_start).abs() > 1e-3;
        let end_adjusted = (cur.end - cur.orig_end).abs() > 1e-3;
        let any_adjusted = start_adjusted || end_adjusted;

        const CLIP_RADIUS: u8 = 7;
        let cp = painter.with_clip_rect(linked.intersect(visible));
        // Softly dim excluded head/tail with rounded outer corners matching the clip card.
        let excluded_tint = Color32::from_black_alpha((145.0 * reveal_t) as u8);
        if prop_left > linked.left() + 0.5 {
            cp.rect_filled(
                Rect::from_min_max(linked.min, Pos2::new(prop_left, linked.bottom())),
                egui::CornerRadius {
                    nw: CLIP_RADIUS,
                    sw: CLIP_RADIUS,
                    ne: 0,
                    se: 0,
                },
                excluded_tint,
            );
        }
        if prop_right < linked.right() - 0.5 {
            cp.rect_filled(
                Rect::from_min_max(Pos2::new(prop_right, linked.top()), linked.max),
                egui::CornerRadius {
                    nw: 0,
                    sw: 0,
                    ne: CLIP_RADIUS,
                    se: CLIP_RADIUS,
                },
                excluded_tint,
            );
        }

        // Subtle audiovisual activity sparkline along the bottom edge of the
        // video strip so every excitement peak across the clip stays readable
        // even inside dimmed regions.
        if !active.activity_curve.is_empty() && video.width() >= 48.0 {
            let band_h = 13.0_f32;
            let band =
                Rect::from_min_max(Pos2::new(video.left(), video.bottom() - band_h), video.max);
            let band_clip = band.intersect(visible);
            if band_clip.width() > 0.0 && band_clip.height() > 0.0 {
                let bp = painter.with_clip_rect(band_clip);
                bp.rect_filled(
                    band,
                    0.0,
                    Color32::from_rgba_unmultiplied(8, 10, 14, (125.0 * reveal_t) as u8),
                );
                let count = active.activity_curve.len();
                let step_w = video.width() / count as f32;
                let mut line_pts: Vec<Pos2> = Vec::with_capacity(count);
                for (i, &sample) in active.activity_curve.iter().enumerate() {
                    let x0 = video.left() + i as f32 * step_w;
                    let x1 = (x0 + step_w).max(x0 + 1.0);
                    if x1 < visible.left() - step_w - 2.0 || x0 > visible.right() + step_w + 2.0 {
                        continue;
                    }
                    let norm = f32::from(sample) / 255.0;
                    let h = if sample > 0 {
                        (norm.powf(0.85) * (band_h - 2.0)).max(1.0)
                    } else {
                        0.0
                    };
                    let y = band.bottom() - h;
                    let xc = 0.5 * (x0 + x1);
                    if h > 0.0 {
                        let inside = xc >= prop_left && xc <= prop_right;
                        let fill_alpha = if inside { 0.32 } else { 0.17 };
                        bp.rect_filled(
                            Rect::from_min_max(Pos2::new(x0, y), Pos2::new(x1, band.bottom())),
                            0.0,
                            theme::SUGGEST.gamma_multiply(fill_alpha * reveal_t),
                        );
                    }
                    line_pts.push(Pos2::new(xc, y));
                }
                if line_pts.len() >= 2 {
                    bp.add(egui::Shape::line(
                        line_pts,
                        Stroke::new(1.25, theme::SUGGEST.gamma_multiply(0.72 * reveal_t)),
                    ));
                }
            }
        }

        // Paint non-selected highlight suggestions as clickable amber regions
        // so all detected moments are immediately visible on the timeline.
        let mut handled_pointer = false;
        let mut switch_to: Option<usize> = None;
        let mut dismiss_idx: Option<usize> = None;
        let mut dismiss_all = false;
        for (idx, item) in active.items.iter().enumerate() {
            if idx == active.selected {
                continue;
            }
            let s_left = (video.left() + (item.start - clip.source_in) as f32 * zoom)
                .clamp(video.left(), video.right());
            let s_right = (video.left() + (item.end - clip.source_in) as f32 * zoom)
                .clamp(s_left + 6.0, video.right());
            let s_rect = Rect::from_min_max(
                Pos2::new(s_left, linked.top()),
                Pos2::new(s_right, linked.bottom()),
            );
            let show_badge = s_rect.width() >= 28.0;
            let show_close = active.items.len() > 1 && s_rect.width() >= 44.0;
            let badge_x = s_rect.left() + 5.0;
            let badge_y = if badge_x < video.left() + 230.0 {
                if !separated {
                    audio.top() + 4.0
                } else {
                    video.top() + 23.0
                }
            } else {
                s_rect.top() + 5.0
            };
            let badge_w = if show_close { 36.0 } else { 22.0 };
            let badge_rect =
                Rect::from_min_size(Pos2::new(badge_x, badge_y), Vec2::new(badge_w, 16.0));
            let close_rect = Rect::from_min_max(
                Pos2::new(badge_rect.right() - 15.0, badge_rect.top()),
                badge_rect.max,
            );
            let mut close_hovered = false;
            let mut close_clicked = false;
            if show_close {
                let close_resp = ui
                    .interact(
                        close_rect.intersect(visible),
                        ui.id().with(("hl-alt-close", clip.id.0, idx)),
                        Sense::click(),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(format!("Dismiss highlight #{}", idx + 1));
                close_hovered = close_resp.hovered();
                if close_hovered {
                    handled_pointer = true;
                }
                if close_resp.clicked() {
                    dismiss_idx = Some(idx);
                    close_clicked = true;
                    handled_pointer = true;
                }
            }
            let resp = ui
                .interact(
                    s_rect.intersect(visible),
                    ui.id().with(("hl-alt", clip.id.0, idx)),
                    Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(format!(
                    "Highlight #{} ({} – {}, {:.1}s) — click to select · right-click or middle-click to dismiss",
                    idx + 1,
                    time(item.start),
                    time(item.end),
                    (item.end - item.start).max(0.0),
                ));
            if resp.secondary_clicked() {
                handled_pointer = true;
            }
            resp.context_menu(|ui| {
                ui.set_min_width(172.0);
                if theme::menu_item(ui, &format!("Select highlight #{}", idx + 1)).clicked() {
                    switch_to = Some(idx);
                    ui.close();
                }
                if theme::menu_item(ui, &format!("Dismiss highlight #{}", idx + 1)).clicked() {
                    dismiss_idx = Some(idx);
                    ui.close();
                }
                if active.items.len() > 1 {
                    ui.separator();
                    if theme::menu_item(ui, "Dismiss all highlights").clicked() {
                        dismiss_all = true;
                        ui.close();
                    }
                }
            });
            let hover_alpha = if resp.hovered() && !close_hovered {
                0.24
            } else {
                0.14
            };
            let stroke_alpha = if resp.hovered() && !close_hovered {
                0.90
            } else {
                0.58
            };
            let alt_color = if item.is_adjusted() {
                theme::ACCENT
            } else {
                theme::SUGGEST
            };
            cp.rect_filled(
                s_rect,
                egui::CornerRadius::same(CLIP_RADIUS),
                alt_color.gamma_multiply(hover_alpha * reveal_t),
            );
            cp.rect_stroke(
                s_rect,
                egui::CornerRadius::same(CLIP_RADIUS),
                Stroke::new(1.5, alt_color.gamma_multiply(stroke_alpha * reveal_t)),
                egui::StrokeKind::Inside,
            );
            if show_badge {
                cp.rect_filled(
                    badge_rect,
                    4.0,
                    Color32::from_rgba_unmultiplied(17, 19, 25, 220),
                );
                let label_center = if show_close {
                    Pos2::new(badge_rect.left() + 11.0, badge_rect.center().y)
                } else {
                    badge_rect.center()
                };
                cp.text(
                    label_center,
                    Align2::CENTER_CENTER,
                    format!("#{}", idx + 1),
                    FontId::monospace(10.0),
                    alt_color,
                );
                if show_close {
                    let x_color = if close_hovered {
                        Color32::from_rgb(248, 113, 113)
                    } else {
                        theme::SECONDARY
                    };
                    icons::paint(&cp, close_rect.center(), 7.5, icons::Icon::Close, x_color);
                }
            }
            if resp.hovered() {
                handled_pointer = true;
            }
            if !close_clicked && resp.middle_clicked() {
                dismiss_idx = Some(idx);
                handled_pointer = true;
            } else if !close_clicked && resp.clicked() {
                switch_to = Some(idx);
                handled_pointer = true;
            }
        }

        // Paint the active kept selection:
        // - The original suggested core stays warm amber so it's always clear
        //   which portion was auto-suggested.
        // - Any manually extended portion outside [orig_start, orig_end] is
        //   tinted cobalt blue with subtle amber dashed ticks separating the
        //   suggestion from your manual adjustment.
        let kept = Rect::from_min_max(
            Pos2::new(prop_left, linked.top()),
            Pos2::new(prop_right, linked.bottom()),
        );
        let core_left = prop_left.max(orig_left);
        let core_right = prop_right.min(orig_right);
        if any_adjusted {
            if prop_left < orig_left - 0.5 {
                cp.rect_filled(
                    Rect::from_min_max(
                        Pos2::new(prop_left, linked.top()),
                        Pos2::new(orig_left.min(prop_right), linked.bottom()),
                    ),
                    egui::CornerRadius {
                        nw: CLIP_RADIUS,
                        sw: CLIP_RADIUS,
                        ne: 0,
                        se: 0,
                    },
                    theme::ACCENT.gamma_multiply(0.14 * reveal_t),
                );
            }
            if prop_right > orig_right + 0.5 {
                cp.rect_filled(
                    Rect::from_min_max(
                        Pos2::new(orig_right.max(prop_left), linked.top()),
                        Pos2::new(prop_right, linked.bottom()),
                    ),
                    egui::CornerRadius {
                        nw: 0,
                        sw: 0,
                        ne: CLIP_RADIUS,
                        se: CLIP_RADIUS,
                    },
                    theme::ACCENT.gamma_multiply(0.14 * reveal_t),
                );
            }
            if core_right > core_left + 0.5 {
                let core = Rect::from_min_max(
                    Pos2::new(core_left, linked.top()),
                    Pos2::new(core_right, linked.bottom()),
                );
                cp.rect_filled(core, 0.0, theme::SUGGEST.gamma_multiply(0.12 * reveal_t));
                for (bx, show) in [
                    (
                        orig_left,
                        start_adjusted
                            && orig_left > prop_left + 4.0
                            && orig_left < prop_right - 4.0,
                    ),
                    (
                        orig_right,
                        end_adjusted
                            && orig_right > prop_left + 4.0
                            && orig_right < prop_right - 4.0,
                    ),
                ] {
                    if show {
                        let mut y = linked.top() + 4.0;
                        while y < linked.bottom() - 4.0 {
                            let y1 = (y + 5.0).min(linked.bottom() - 4.0);
                            cp.line_segment(
                                [Pos2::new(bx, y), Pos2::new(bx, y1)],
                                Stroke::new(1.5, theme::SUGGEST.gamma_multiply(0.8 * reveal_t)),
                            );
                            y += 9.0;
                        }
                    }
                }
            }
        } else {
            cp.rect_filled(
                kept,
                egui::CornerRadius::same(CLIP_RADIUS),
                theme::SUGGEST.gamma_multiply(0.09 * reveal_t),
            );
        }
        let frame_color = if any_adjusted {
            theme::ACCENT
        } else {
            theme::SUGGEST
        };
        cp.rect_stroke(
            kept,
            egui::CornerRadius::same(CLIP_RADIUS),
            Stroke::new(2.5, frame_color.gamma_multiply(reveal_t)),
            egui::StrokeKind::Inside,
        );
        if active.items.len() > 1 && kept.width() >= 42.0 {
            let show_close = kept.width() >= 58.0;
            let badge_x = kept.left() + 12.0;
            let badge_y = if badge_x < video.left() + 230.0 {
                if !separated {
                    audio.top() + 4.0
                } else {
                    video.top() + 23.0
                }
            } else {
                kept.top() + 5.0
            };
            let badge_w = if show_close { 36.0 } else { 22.0 };
            let badge_rect =
                Rect::from_min_size(Pos2::new(badge_x, badge_y), Vec2::new(badge_w, 16.0));
            let close_rect = Rect::from_min_max(
                Pos2::new(badge_rect.right() - 15.0, badge_rect.top()),
                badge_rect.max,
            );
            let mut close_hovered = false;
            if show_close {
                let close_resp = ui
                    .interact(
                        close_rect.intersect(visible),
                        ui.id().with(("hl-active-close", clip.id.0)),
                        Sense::click(),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(format!("Dismiss highlight #{}", active.selected + 1));
                close_hovered = close_resp.hovered();
                if close_hovered {
                    handled_pointer = true;
                }
                if close_resp.clicked() {
                    dismiss_idx = Some(active.selected);
                    handled_pointer = true;
                }
            }
            cp.rect_filled(
                badge_rect,
                4.0,
                Color32::from_rgba_unmultiplied(17, 19, 25, 232),
            );
            let label_center = if show_close {
                Pos2::new(badge_rect.left() + 11.0, badge_rect.center().y)
            } else {
                badge_rect.center()
            };
            cp.text(
                label_center,
                Align2::CENTER_CENTER,
                format!("#{}", active.selected + 1),
                FontId::monospace(10.0),
                frame_color,
            );
            if show_close {
                let x_color = if close_hovered {
                    Color32::from_rgb(248, 113, 113)
                } else {
                    theme::SECONDARY
                };
                icons::paint(&cp, close_rect.center(), 7.5, icons::Icon::Close, x_color);
            }
        }

        let frame_step = source
            .map(|s| s.rate.frame_seconds())
            .unwrap_or(1.0 / 30.0)
            .max(1.0 / 240.0);

        for (edge, x, key, edge_adjusted) in [
            (1_u8, prop_left, "highlight-handle-start", start_adjusted),
            (2_u8, prop_right, "highlight-handle-end", end_adjusted),
        ] {
            let drag_active = self
                .highlight
                .active
                .as_ref()
                .is_some_and(|a| a.drag == Some(edge));
            let base_w = 9.0_f32;
            let hit_center_x = if edge == 1 {
                x + base_w * 0.5
            } else {
                x - base_w * 0.5
            };
            let hit = Rect::from_center_size(
                Pos2::new(hit_center_x, linked.center().y),
                Vec2::new(18.0, linked.height()),
            );
            let resp = ui.interact(
                hit,
                ui.id().with(("highlight-edge", clip.id.0, edge)),
                Sense::click_and_drag(),
            );
            self.controls.insert(key, hit);
            let active_edge = resp.hovered() || resp.dragged() || drag_active;
            let edge_t = ui.ctx().animate_bool_with_time(
                ui.id().with(("hl-edge-h", clip.id.0, edge)),
                active_edge,
                0.11,
            );
            if active_edge {
                handled_pointer = true;
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            }
            if resp.drag_started() && self.highlight.active.is_some() {
                self.highlight.push_undo();
                if let Some(state) = &mut self.highlight.active {
                    state.drag = Some(edge);
                }
                self.playing = false;
                self.highlight.preview_end = None;
                self.library_preview = false;
                self.selected_audio = None;
                self.selected = Some(clip.id);
            }
            if (resp.dragged() || drag_active)
                && ui.input(|i| i.pointer.primary_down())
                && let Some(pointer) = ui.input(|i| i.pointer.latest_pos())
                && let Some(state) = &mut self.highlight.active
            {
                let raw_source = clip.source_in + f64::from((pointer.x - video.left()) / zoom);
                let snapped = (raw_source / frame_step).round() * frame_step;
                let item = state.current_mut();
                if edge == 1 {
                    item.start =
                        snapped.clamp(clip.source_in, (item.end - frame_step).max(clip.source_in));
                    let tl = clip.timeline_start + (item.start - clip.source_in);
                    self.seek(tl);
                } else {
                    item.end = snapped.clamp(
                        (item.start + frame_step).min(clip.source_out),
                        clip.source_out,
                    );
                    let tl = clip.timeline_start + (item.end - clip.source_in);
                    self.seek(tl);
                }
                handled_pointer = true;
            }
            if !ui.input(|i| i.pointer.primary_down())
                && let Some(state) = &mut self.highlight.active
                && state.drag == Some(edge)
            {
                state.drag = None;
            }

            // Rounded end-cap handle: amber when matching the original suggestion,
            // cobalt blue once manually dragged so manual boundaries stand out.
            let handle_w = (8.5 + 2.0 * edge_t).min(kept.width() * 0.45).max(4.0);
            let handle_x = if edge == 1 { x } else { x - handle_w };
            let handle_rect = Rect::from_min_size(
                Pos2::new(handle_x, linked.top()),
                Vec2::new(handle_w, linked.height()),
            );
            let corner = if edge == 1 {
                egui::CornerRadius {
                    nw: CLIP_RADIUS,
                    sw: CLIP_RADIUS,
                    ne: 0,
                    se: 0,
                }
            } else {
                egui::CornerRadius {
                    nw: 0,
                    sw: 0,
                    ne: CLIP_RADIUS,
                    se: CLIP_RADIUS,
                }
            };
            let (handle_fill, grip_color) = if edge_adjusted {
                (
                    theme::lerp_color(theme::ACCENT, theme::ACCENT_SOFT, edge_t),
                    Color32::WHITE.gamma_multiply(0.92),
                )
            } else {
                (
                    theme::lerp_color(theme::SUGGEST, Color32::from_rgb(255, 196, 82), edge_t),
                    Color32::from_rgb(26, 18, 4),
                )
            };
            cp.rect_filled(handle_rect, corner, handle_fill.gamma_multiply(reveal_t));
            cp.line_segment(
                [
                    Pos2::new(handle_rect.center().x, handle_rect.center().y - 10.0),
                    Pos2::new(handle_rect.center().x, handle_rect.center().y + 10.0),
                ],
                Stroke::new(2.0, grip_color),
            );
        }

        if dismiss_all {
            self.dismiss_highlight();
        } else if let Some(idx) = dismiss_idx {
            self.dismiss_highlight_at(idx);
        } else if let Some(idx) = switch_to {
            self.select_highlight_index(idx);
        }

        handled_pointer
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_active(selected: usize) -> ActiveHighlight {
        ActiveHighlight {
            clip_id: ClipId(1),
            source_id: SourceId(1),
            clip_in: 0.0,
            clip_out: 180.0,
            items: vec![
                HighlightRange {
                    orig_start: 10.0,
                    orig_end: 25.0,
                    start: 10.0,
                    end: 25.0,
                },
                HighlightRange {
                    orig_start: 60.0,
                    orig_end: 80.0,
                    start: 60.0,
                    end: 80.0,
                },
                HighlightRange {
                    orig_start: 120.0,
                    orig_end: 140.0,
                    start: 120.0,
                    end: 140.0,
                },
            ],
            selected,
            activity_curve: Arc::from([]),
            drag: None,
        }
    }

    #[test]
    fn individual_highlight_dismissal_preserves_focus_and_clears_when_empty() {
        // Removing an earlier item keeps focus on the same selected highlight.
        let mut active = sample_active(2);
        assert_eq!(active.remove_at(0), Some((true, false)));
        assert_eq!(active.items.len(), 2);
        assert_eq!(active.selected, 1);
        assert_eq!(active.start(), 120.0);

        // Removing the last (active) item moves focus to the previous remaining item.
        assert_eq!(active.remove_at(1), Some((true, true)));
        assert_eq!(active.items.len(), 1);
        assert_eq!(active.selected, 0);
        assert_eq!(active.start(), 60.0);

        // Removing the final item signals the overlay should clear completely.
        assert_eq!(active.remove_at(0), Some((false, true)));
        assert!(active.items.is_empty());
        assert_eq!(active.remove_at(0), None);
    }

    #[test]
    fn highlight_state_undo_and_redo_restore_dismissals_and_handle_edits() {
        let mut state = HighlightState {
            active: Some(sample_active(1)),
            ..Default::default()
        };
        assert!(!state.can_undo());
        assert!(!state.can_redo());

        // Dismiss #1 (index 0), then dismiss all.
        state.push_undo();
        state.active.as_mut().unwrap().remove_at(0);
        assert_eq!(state.active.as_ref().unwrap().items.len(), 2);

        state.push_undo();
        state.active = None;
        assert!(state.active.is_none());
        assert!(state.can_undo());

        // First Ctrl+Z brings back the 2 remaining highlights.
        assert!(state.undo());
        assert_eq!(state.active.as_ref().unwrap().items.len(), 2);
        assert!(state.can_redo());

        // Second Ctrl+Z brings back all 3 highlights.
        assert!(state.undo());
        assert_eq!(state.active.as_ref().unwrap().items.len(), 3);
        assert!(!state.can_undo());

        // Ctrl+Y reapplies the first dismissal.
        assert!(state.redo());
        assert_eq!(state.active.as_ref().unwrap().items.len(), 2);

        // Clearing history resets both stacks (e.g. after a real timeline edit).
        state.clear_history();
        assert!(!state.can_undo());
        assert!(!state.can_redo());
    }
}
