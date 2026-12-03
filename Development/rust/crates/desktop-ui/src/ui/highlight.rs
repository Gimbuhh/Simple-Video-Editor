use super::*;

pub(super) struct PendingHighlight {
    pub job_id: u64,
    pub clip_id: ClipId,
    pub cancel: Cancel,
    pub auto_apply: bool,
}

#[derive(Clone, Debug)]
pub(super) struct ActiveHighlight {
    pub clip_id: ClipId,
    pub source_id: SourceId,
    pub clip_in: f64,
    pub clip_out: f64,
    pub start: f64,
    pub end: f64,
    pub drag: Option<u8>, // 1 = start boundary, 2 = end boundary
}

#[derive(Default)]
pub(super) struct HighlightState {
    pub pending: Option<PendingHighlight>,
    pub active: Option<ActiveHighlight>,
    pub preview_end: Option<f64>,
    pub next_job: u64,
}

impl HighlightState {
    pub fn cancel_pending(&mut self) {
        if let Some(pending) = self.pending.take() {
            pending.cancel.store(true, Ordering::Release);
        }
    }

    pub fn clear(&mut self) {
        self.cancel_pending();
        self.active = None;
        self.preview_end = None;
    }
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
            self.message = "Section is too short for a highlight suggestion".into();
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
        });

        let tx = self.tx.clone();
        let options = media_engine::HighlightOptions {
            range_start: clip.source_in,
            range_end: Some(clip.source_out),
            audio_stream,
            low_priority,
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
                if let Some(suggestion) = report.suggestion {
                    let start = suggestion.start.clamp(clip_in, clip_out);
                    let end = suggestion.end.clamp(start, clip_out);
                    self.highlight.active = Some(ActiveHighlight {
                        clip_id,
                        source_id,
                        clip_in,
                        clip_out,
                        start,
                        end,
                        drag: None,
                    });
                    self.selected_audio = None;
                    self.selected = Some(clip_id);
                    self.library_preview = false;
                    if auto_apply {
                        self.accept_highlight();
                    } else {
                        self.message.clear();
                    }
                } else {
                    self.message = "No clear highlight found".into();
                }
            }
            Err(err) => {
                if err != "Operation canceled" {
                    self.message = format!("Highlight analysis failed: {err}");
                }
            }
        }
    }

    pub(super) fn sync_highlight_validity(&mut self) {
        if let Some(active) = &self.highlight.active {
            let valid = self.editor.timeline().clips().iter().any(|c| {
                c.id == active.clip_id
                    && c.source == active.source_id
                    && (c.source_in - active.clip_in).abs() < 1e-6
                    && (c.source_out - active.clip_out).abs() < 1e-6
            });
            if !valid {
                self.highlight.active = None;
                self.highlight.preview_end = None;
            }
        }
        if let Some(pending) = &self.highlight.pending
            && !self
                .editor
                .timeline()
                .clips()
                .iter()
                .any(|c| c.id == pending.clip_id)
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
        let tl_start = clip.timeline_start + (active.start - clip.source_in).max(0.0);
        let tl_end = clip.timeline_start + (active.end - clip.source_in).max(0.0);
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
        self.apply(Command::TrimAnchored {
            clip: clip.id,
            start: active.start,
            end: active.end,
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
        self.message.clear();
    }

    pub(super) fn dismiss_highlight(&mut self) {
        self.highlight.clear();
    }

    pub(super) fn highlight_toolbar_controls(&mut self, ui: &mut egui::Ui) {
        for key in [
            "suggest-highlight",
            "highlight-cancel",
            "highlight-preview",
            "highlight-accept",
            "highlight-dismiss",
        ] {
            self.controls.remove(key);
        }

        if self.highlight.pending.is_some() {
            ui.separator();
            ui.spinner();
            ui.label(egui::RichText::new("Finding highlight…").color(theme::SECONDARY));
            let cancel = ui
                .add(theme::row_button("Cancel"))
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            self.controls.insert("highlight-cancel", cancel.rect);
            if cancel.clicked() {
                self.highlight.cancel_pending();
            }
            return;
        }

        if let Some(active) = &self.highlight.active {
            let range_text = format!("{} – {}", time(active.start), time(active.end));
            ui.separator();
            let preview = ui
                .add(theme::row_button("Preview"))
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(format!("Play suggested highlight ({range_text})"));
            self.controls.insert("highlight-preview", preview.rect);
            if preview.clicked() {
                self.preview_highlight();
            }
            let accept = ui
                .add(
                    theme::row_button("Accept")
                        .fill(theme::SUGGEST_SURFACE)
                        .stroke(Stroke::new(1.0, theme::SUGGEST)),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("Apply the suggested trim (undoable with Ctrl+Z)");
            self.controls.insert("highlight-accept", accept.rect);
            if accept.clicked() {
                self.accept_highlight();
                return;
            }
            let dismiss = ui
                .add(theme::row_button("Dismiss"))
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("Dismiss suggestion (Esc)");
            self.controls.insert("highlight-dismiss", dismiss.rect);
            if dismiss.clicked() {
                self.dismiss_highlight();
            }
            return;
        }

        if !self.timeline().clips().is_empty() {
            ui.separator();
            let enabled = self.can_suggest_highlight();
            let suggest = ui
                .add_enabled(enabled, theme::row_button("Suggest highlight"))
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("Analyze the selected section and propose trim boundaries")
                .on_disabled_hover_text(
                    "Select a video section of at least 15 seconds to suggest a highlight",
                );
            self.controls.insert("suggest-highlight", suggest.rect);
            if suggest.clicked()
                && let Some(clip) = self.highlight_target_clip()
            {
                self.request_highlight(clip.id, false, false);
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
        let Some(active) = self.highlight.active.clone() else {
            return false;
        };
        if active.clip_id != clip.id {
            return false;
        }
        let linked = if separated { video } else { video.union(audio) };
        let prop_left = (video.left() + (active.start - clip.source_in) as f32 * zoom)
            .clamp(video.left(), video.right());
        let prop_right = (video.left() + (active.end - clip.source_in) as f32 * zoom)
            .clamp(prop_left + 2.0, video.right());

        let cp = painter.with_clip_rect(linked.intersect(visible));
        // Softly dim excluded head/tail without obscuring thumbnails or waveforms.
        let excluded_tint = Color32::from_black_alpha(125);
        if prop_left > linked.left() + 0.5 {
            cp.rect_filled(
                Rect::from_min_max(linked.min, Pos2::new(prop_left, linked.bottom())),
                0.0,
                excluded_tint,
            );
        }
        if prop_right < linked.right() - 0.5 {
            cp.rect_filled(
                Rect::from_min_max(Pos2::new(prop_right, linked.top()), linked.max),
                0.0,
                excluded_tint,
            );
        }

        // Visually distinct warm amber frame around the proposed highlight range.
        let kept = Rect::from_min_max(
            Pos2::new(prop_left, linked.top()),
            Pos2::new(prop_right, linked.bottom()),
        );
        cp.rect_filled(kept, 0.0, theme::SUGGEST.gamma_multiply(0.08));
        cp.line_segment(
            [
                Pos2::new(prop_left, linked.top() + 1.0),
                Pos2::new(prop_right, linked.top() + 1.0),
            ],
            Stroke::new(2.0, theme::SUGGEST),
        );
        cp.line_segment(
            [
                Pos2::new(prop_left, linked.bottom() - 1.0),
                Pos2::new(prop_right, linked.bottom() - 1.0),
            ],
            Stroke::new(2.0, theme::SUGGEST),
        );

        let mut handled_pointer = false;
        let frame_step = source
            .map(|s| s.rate.frame_seconds())
            .unwrap_or(1.0 / 30.0)
            .max(1.0 / 240.0);

        for (edge, x, key) in [
            (1_u8, prop_left, "highlight-handle-start"),
            (2_u8, prop_right, "highlight-handle-end"),
        ] {
            let hit = Rect::from_center_size(
                Pos2::new(x, linked.center().y),
                Vec2::new(14.0, linked.height()),
            );
            let resp = ui.interact(
                hit,
                ui.id().with(("highlight-edge", clip.id.0, edge)),
                Sense::click_and_drag(),
            );
            self.controls.insert(key, hit);
            let active_edge = resp.hovered()
                || resp.dragged()
                || self
                    .highlight
                    .active
                    .as_ref()
                    .is_some_and(|a| a.drag == Some(edge));
            if active_edge {
                handled_pointer = true;
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            }
            if resp.drag_started()
                && let Some(state) = &mut self.highlight.active
            {
                state.drag = Some(edge);
                self.playing = false;
                self.highlight.preview_end = None;
                self.library_preview = false;
                self.selected_audio = None;
                self.selected = Some(clip.id);
            }
            if (resp.dragged()
                || self
                    .highlight
                    .active
                    .as_ref()
                    .is_some_and(|a| a.drag == Some(edge)))
                && ui.input(|i| i.pointer.primary_down())
                && let Some(pointer) = ui.input(|i| i.pointer.latest_pos())
                && let Some(state) = &mut self.highlight.active
            {
                let raw_source = clip.source_in + f64::from((pointer.x - video.left()) / zoom);
                let snapped = (raw_source / frame_step).round() * frame_step;
                if edge == 1 {
                    state.start =
                        snapped.clamp(clip.source_in, (state.end - frame_step).max(clip.source_in));
                    let tl = clip.timeline_start + (state.start - clip.source_in);
                    self.seek(tl);
                } else {
                    state.end = snapped.clamp(
                        (state.start + frame_step).min(clip.source_out),
                        clip.source_out,
                    );
                    let tl = clip.timeline_start + (state.end - clip.source_in);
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

            // Paint crisp boundary bar + tactile grip pill.
            cp.line_segment(
                [Pos2::new(x, linked.top()), Pos2::new(x, linked.bottom())],
                Stroke::new(if active_edge { 3.0 } else { 2.0 }, theme::SUGGEST),
            );
            let pill_x = if edge == 1 { x } else { x - 7.0 };
            let pill = Rect::from_min_size(
                Pos2::new(pill_x, video.center().y - 11.0),
                Vec2::new(7.0, 22.0),
            );
            cp.rect_filled(pill, 2.5, theme::SUGGEST);
            cp.line_segment(
                [
                    Pos2::new(pill.center().x, pill.top() + 5.0),
                    Pos2::new(pill.center().x, pill.bottom() - 5.0),
                ],
                Stroke::new(1.5, theme::CANVAS),
            );
        }

        handled_pointer
    }
}
