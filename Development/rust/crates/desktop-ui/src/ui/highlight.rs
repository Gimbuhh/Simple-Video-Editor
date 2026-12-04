use super::*;

pub(super) struct PendingHighlight {
    pub job_id: u64,
    pub clip_id: ClipId,
    pub cancel: Cancel,
    pub auto_apply: bool,
    pub started_at: Instant,
}

#[derive(Clone, Debug)]
pub(super) struct ActiveHighlight {
    pub clip_id: ClipId,
    pub source_id: SourceId,
    pub clip_in: f64,
    pub clip_out: f64,
    pub orig_start: f64,
    pub orig_end: f64,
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
            started_at: Instant::now(),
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
                        orig_start: start,
                        orig_end: end,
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
                        self.show_toast(format!(
                            "Highlight ready: {} – {} ({:.1}s) · Space to preview",
                            time(start),
                            time(end),
                            dur
                        ));
                    }
                } else {
                    self.message = "No clear highlight found".into();
                    self.show_toast("No clear highlight found in this section".into());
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
        let trimmed_dur = (active.end - active.start).max(0.0);
        self.message.clear();
        self.show_toast(format!(
            "Trimmed to highlight ({trimmed_dur:.1}s) · Ctrl+Z to undo"
        ));
    }

    pub(super) fn dismiss_highlight(&mut self) {
        self.highlight.clear();
    }

    pub(super) fn highlight_toolbar_controls(&mut self, ui: &mut egui::Ui) {
        self.controls.remove("suggest-highlight");
        self.controls.remove("highlight-cancel");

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
                            egui::RichText::new("Finding highlight…")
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
        let prop_left = (video.left() + (active.start - clip.source_in) as f32 * zoom)
            .clamp(video.left(), video.right());
        let prop_right = (video.left() + (active.end - clip.source_in) as f32 * zoom)
            .clamp(prop_left + 2.0, video.right());
        let orig_left = (video.left() + (active.orig_start - clip.source_in) as f32 * zoom)
            .clamp(video.left(), video.right());
        let orig_right = (video.left() + (active.orig_end - clip.source_in) as f32 * zoom)
            .clamp(orig_left + 2.0, video.right());
        let start_adjusted = (active.start - active.orig_start).abs() > 1e-3;
        let end_adjusted = (active.end - active.orig_end).abs() > 1e-3;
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

        // Paint the kept selection:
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

        let mut handled_pointer = false;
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
            if (resp.dragged() || drag_active)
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

        // Re-read current active bounds so the pill readout updates live mid-drag.
        let (live_start, live_end) = self
            .highlight
            .active
            .as_ref()
            .map_or((active.start, active.end), |a| (a.start, a.end));
        let live_adjusted = (live_start - active.orig_start).abs() > 1e-3
            || (live_end - active.orig_end).abs() > 1e-3;
        let dur = (live_end - live_start).max(0.0);
        let dur_text = if live_adjusted {
            format!("{dur:.1}s · Adjusted")
        } else {
            format!("{dur:.1}s")
        };
        let range_text = format!("{} – {}", time(live_start), time(live_end));
        let orig_range_text = format!("{} – {}", time(active.orig_start), time(active.orig_end));

        // Floating pill toolbar anchored directly above the highlighted bracket:
        // [ ✦ 46.8s  Preview  Accept  × ]  (or cobalt [ ✦ 52.1s · Adjusted  Preview  Apply  × ])
        let dur_font = FontId::monospace(11.5);
        let dur_color = if live_adjusted {
            theme::ACCENT_SOFT
        } else {
            theme::SUGGEST_TEXT
        };
        let dur_galley = ui
            .painter()
            .layout_no_wrap(dur_text, dur_font.clone(), dur_color);
        let dur_cap_y = theme::cap_center_y(ui, dur_font);
        let dur_w = dur_galley.size().x.ceil();
        let pad_x = 9.0_f32;
        let gap = 6.0_f32;
        let preview_w = 58.0_f32;
        let accept_w = 56.0_f32;
        let close_w = 20.0_f32;
        let bar_w =
            pad_x + 12.0 + 5.0 + dur_w + gap + preview_w + 5.0 + accept_w + 4.0 + close_w + 6.0;
        let bar_h = 26.0_f32;
        let ideal_x = ((prop_left + prop_right) * 0.5 - bar_w * 0.5).clamp(
            visible.left() + 68.0,
            (visible.right() - bar_w - 8.0).max(visible.left() + 68.0),
        );
        let bar_y = (video.top() - bar_h - 4.0).max(visible.top() + 1.0);
        let bar_rect = Rect::from_min_size(Pos2::new(ideal_x, bar_y), Vec2::new(bar_w, bar_h));

        let mut do_preview = false;
        let mut do_accept = false;
        let mut do_dismiss = false;

        let bar_painter = ui.painter();
        let pill_border = if live_adjusted {
            theme::ACCENT.gamma_multiply(0.68)
        } else {
            theme::SUGGEST.gamma_multiply(0.62)
        };
        bar_painter.rect(
            bar_rect,
            13.0,
            Color32::from_rgba_unmultiplied(17, 19, 25, 245),
            Stroke::new(1.0, pill_border),
            egui::StrokeKind::Inside,
        );
        let sparkle_center = Pos2::new(bar_rect.left() + pad_x + 6.0, bar_rect.center().y);
        icons::paint(
            bar_painter,
            sparkle_center,
            11.0,
            icons::Icon::Sparkle,
            theme::SUGGEST,
        );
        let dur_left = bar_rect.left() + pad_x + 12.0 + 5.0;
        let ppp = ui.pixels_per_point();
        let dur_pos = Pos2::new(
            (dur_left * ppp).round() / ppp,
            ((bar_rect.center().y - dur_cap_y) * ppp).round() / ppp,
        );
        bar_painter.galley(dur_pos, dur_galley, dur_color);
        let dur_hit = Rect::from_min_max(
            Pos2::new(bar_rect.left() + pad_x, bar_rect.top()),
            Pos2::new(dur_left + dur_w, bar_rect.bottom()),
        );
        let dur_tip = if live_adjusted {
            format!("Adjusted: {range_text} (suggested: {orig_range_text})")
        } else {
            format!("{range_text} — drag the gold handles to adjust")
        };
        ui.interact(
            dur_hit,
            ui.id().with(("hl-dur-tip", clip.id.0)),
            Sense::hover(),
        )
        .on_hover_text(dur_tip);

        let controls_left = dur_left + dur_w + gap;
        let controls_rect = Rect::from_min_max(
            Pos2::new(controls_left, bar_rect.top() + 3.0),
            Pos2::new(bar_rect.right() - 4.0, bar_rect.bottom() - 3.0),
        );
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(controls_rect)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
            |ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                let preview = theme::studio_button(
                    ui,
                    theme::ButtonTone::Soft,
                    None,
                    None,
                    "Preview",
                    Vec2::new(preview_w, 20.0),
                    20.0,
                )
                .on_hover_text(format!("Play selected range ({range_text})"));
                self.controls.insert("highlight-preview", preview.rect);
                if preview.clicked() {
                    do_preview = true;
                }

                let (accept_tone, accept_label) = if live_adjusted {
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
                    Vec2::new(accept_w, 20.0),
                    20.0,
                )
                .on_hover_text("Apply this trim (undoable with Ctrl+Z)");
                self.controls.insert("highlight-accept", accept.rect);
                if accept.clicked() {
                    do_accept = true;
                }

                let dismiss = theme::icon_button(
                    ui,
                    icons::Icon::Close,
                    "Dismiss suggestion (Esc)",
                    theme::ButtonTone::Ghost,
                    close_w,
                );
                self.controls.insert("highlight-dismiss", dismiss.rect);
                if dismiss.clicked() {
                    do_dismiss = true;
                }
            },
        );
        if ui.rect_contains_pointer(bar_rect) {
            handled_pointer = true;
        }

        if do_preview {
            self.preview_highlight();
        } else if do_accept {
            self.accept_highlight();
        } else if do_dismiss {
            self.dismiss_highlight();
        }

        handled_pointer
    }
}
