use super::*;

impl EditorApp {
    pub(super) fn timeline_ui(&mut self, ctx: &egui::Context) {
        self.controls.remove("drop-preview");
        self.controls.remove("separate-audio");
        self.controls.remove("timeline-fit");
        for key in [
            "clip-menu-split",
            "clip-menu-trim-before",
            "clip-menu-trim-after",
        ] {
            self.controls.remove(key);
        }
        self.timeline_focus = None;
        egui::TopBottomPanel::bottom("timeline")
            .frame(theme::canvas_gutter(egui::Margin {
                left: 8,
                right: 8,
                top: 0,
                bottom: 8,
            }))
            .resizable(true)
            .default_height(238.0)
            .height_range(
                if !self.editor.metadata().audio_items.is_empty() && self.has_linked_audio_lane() {
                    276.0
                } else {
                    234.0
                }..=450.0,
            )
            .show(ctx, |ui| {
                let card =
                    theme::studio_card_frame(egui::Margin::symmetric(11, 9)).show(ui, |ui| {
                        ui.set_min_height(ui.available_height());
                        if self.busy && !self.exporting {
                            ui.disable();
                        }
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            if self.timeline().clips().is_empty()
                                && !self.editor.can_undo()
                                && !self.editor.can_redo()
                            {
                                ui.label(
                                    egui::RichText::new("Timeline")
                                        .font(FontId::new(
                                            14.0,
                                            egui::FontFamily::Name("ui-semibold".into()),
                                        ))
                                        .color(theme::SECONDARY),
                                );
                                return;
                            }
                            let undo = ui
                                .add_enabled_ui(
                                    self.highlight.can_undo() || self.editor.can_undo(),
                                    |ui| {
                                        theme::icon_button(
                                            ui,
                                            icons::Icon::Undo,
                                            "Undo (Ctrl+Z)",
                                            theme::ButtonTone::Ghost,
                                            27.0,
                                        )
                                    },
                                )
                                .inner;
                            self.controls.insert("undo", undo.rect);
                            if undo.clicked() {
                                self.history(false);
                                self.request_key.clear();
                            }
                            if ui
                                .add_enabled_ui(
                                    self.highlight.can_redo() || self.editor.can_redo(),
                                    |ui| {
                                        theme::icon_button(
                                            ui,
                                            icons::Icon::Redo,
                                            "Redo (Ctrl+Y)",
                                            theme::ButtonTone::Ghost,
                                            27.0,
                                        )
                                    },
                                )
                                .inner
                                .clicked()
                            {
                                self.history(true);
                                self.request_key.clear();
                            }
                            let (sep, _) =
                                ui.allocate_exact_size(Vec2::new(7.0, 16.0), Sense::hover());
                            ui.painter().line_segment(
                                [
                                    Pos2::new(sep.center().x, sep.top()),
                                    Pos2::new(sep.center().x, sep.bottom()),
                                ],
                                Stroke::new(1.0, theme::BORDER),
                            );
                            if ui
                                .add_enabled_ui(self.can_split(), |ui| {
                                    theme::studio_button(
                                        ui,
                                        theme::ButtonTone::Ghost,
                                        Some(icons::Icon::Scissors),
                                        None,
                                        "Split",
                                        Vec2::new(62.0, 27.0),
                                        27.0,
                                    )
                                })
                                .inner
                                .on_hover_text("Split at the playhead (S / Ctrl+B)")
                                .clicked()
                            {
                                self.split();
                            }
                            if ui
                                .add_enabled_ui(
                                    (self.selected_audio.is_some() || self.selected.is_some())
                                        && !self.library_preview,
                                    |ui| {
                                        theme::studio_button(
                                            ui,
                                            theme::ButtonTone::Ghost,
                                            Some(icons::Icon::Trash),
                                            None,
                                            "Delete",
                                            Vec2::new(68.0, 27.0),
                                            27.0,
                                        )
                                    },
                                )
                                .inner
                                .clicked()
                                && let Some(clip) = self.selected_audio.or(self.selected)
                            {
                                self.apply(Command::Delete { clip });
                                self.selected = None;
                            }
                            self.highlight_toolbar_controls(ui);
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.spacing_mut().item_spacing.x = 4.0;
                                    let fit_button = theme::studio_button(
                                        ui,
                                        theme::ButtonTone::Soft,
                                        None,
                                        None,
                                        "Fit",
                                        Vec2::new(40.0, 25.0),
                                        25.0,
                                    );
                                    self.controls.insert("timeline-fit", fit_button.rect);
                                    if fit_button.clicked() {
                                        self.fit_timeline = true;
                                    }
                                    let minimum_zoom = timeline_fit_zoom(
                                        ui.available_width(),
                                        self.editor.metadata().duration(self.timeline()),
                                    )
                                    .min(0.05);
                                    if theme::icon_button(
                                        ui,
                                        icons::Icon::ZoomIn,
                                        "Zoom in",
                                        theme::ButtonTone::Ghost,
                                        24.0,
                                    )
                                    .clicked()
                                    {
                                        self.zoom = (self.zoom * 1.25).min(500.0);
                                    }
                                    let mut zoom_val = f64::from(self.zoom);
                                    theme::slim_slider(
                                        ui,
                                        &mut zoom_val,
                                        f64::from(minimum_zoom),
                                        500.0,
                                        true,
                                        88.0,
                                        "Zoom",
                                    );
                                    self.zoom = zoom_val as f32;
                                    if theme::icon_button(
                                        ui,
                                        icons::Icon::ZoomOut,
                                        "Zoom out",
                                        theme::ButtonTone::Ghost,
                                        24.0,
                                    )
                                    .clicked()
                                    {
                                        self.zoom = (self.zoom / 1.25).max(minimum_zoom);
                                    }
                                },
                            );
                        });
                        ui.add_space(6.0);
                        let fit = std::mem::take(&mut self.fit_timeline);
                        let viewport_width = ui.available_width();
                        let timeline_duration = self.editor.metadata().duration(self.timeline());
                        let minimum_zoom =
                            timeline_fit_zoom(viewport_width, timeline_duration).min(0.05);
                        if fit {
                            self.zoom = timeline_fit_zoom(viewport_width, timeline_duration);
                        }
                        let dragged_duration = egui::DragAndDrop::payload::<SourceId>(ctx)
                            .and_then(|id| {
                                self.editor
                                    .metadata()
                                    .sources
                                    .iter()
                                    .find(|s| s.id == *id)
                                    .map(|s| s.duration)
                            })
                            .unwrap_or(0.0);
                        let duration = (timeline_duration + dragged_duration).max(5.0);
                        let height = (ui.available_height() - 2.0).max(146.0);
                        let scroll_id = ui.make_persistent_id(egui::Id::new("timeline-scroll"));
                        if fit {
                            // Reset pan and momentum, not just zoom, after fitting.
                            egui::scroll_area::State::default().store(ctx, scroll_id);
                        } else if !ctx.is_popup_open()
                            && !self.quick_clip.open
                            && !self.batch_export.open
                        {
                            let viewport_rect = Rect::from_min_size(
                                ui.cursor().min,
                                Vec2::new(viewport_width, height),
                            );
                            if let Some(pointer) = ctx
                                .input(|i| i.pointer.hover_pos())
                                .filter(|p| viewport_rect.contains(*p))
                            {
                                let zoom_factor = ctx.input_mut(|i| {
                                    let ctrl = i.modifiers.ctrl || i.modifiers.command;
                                    let z = i.zoom_delta();
                                    let factor = if (z - 1.0).abs() > 0.001 {
                                        i.smooth_scroll_delta = Vec2::ZERO;
                                        i.raw_scroll_delta = Vec2::ZERO;
                                        Some(z)
                                    } else if ctrl && i.smooth_scroll_delta.y.abs() > 0.01 {
                                        let f = 1.0025_f32.powf(i.smooth_scroll_delta.y);
                                        i.smooth_scroll_delta = Vec2::ZERO;
                                        i.raw_scroll_delta = Vec2::ZERO;
                                        Some(f)
                                    } else {
                                        None
                                    };
                                    if factor.is_none()
                                        && !ctrl
                                        && i.smooth_scroll_delta.y.abs() > 0.01
                                        && i.smooth_scroll_delta.x.abs()
                                            < i.smooth_scroll_delta.y.abs()
                                    {
                                        // Plain vertical scroll wheel pans the horizontal timeline.
                                        i.smooth_scroll_delta.x += i.smooth_scroll_delta.y;
                                        i.smooth_scroll_delta.y = 0.0;
                                        i.raw_scroll_delta.x += i.raw_scroll_delta.y;
                                        i.raw_scroll_delta.y = 0.0;
                                    }
                                    factor
                                });
                                if let Some(factor) = zoom_factor {
                                    let old_zoom = self.zoom;
                                    let new_zoom = (old_zoom * factor).clamp(minimum_zoom, 500.0);
                                    if (new_zoom - old_zoom).abs() > 1e-4 {
                                        let mut state =
                                            egui::scroll_area::State::load(ctx, scroll_id)
                                                .unwrap_or_default();
                                        let cursor_local_x = pointer.x - viewport_rect.left();
                                        state.offset.x = zoom_anchored_scroll_x(
                                            state.offset.x,
                                            cursor_local_x,
                                            old_zoom,
                                            new_zoom,
                                            viewport_width,
                                            duration,
                                        );
                                        state.store(ctx, scroll_id);
                                        self.zoom = new_zoom;
                                    }
                                }
                            }
                        }
                        let zoom = self.zoom;
                        let width = (duration as f32 * zoom + 100.0).max(viewport_width);
                        egui::ScrollArea::horizontal()
                            .id_salt("timeline-scroll")
                            .show(ui, |ui| {
                                let (rect, response) = ui.allocate_exact_size(
                                    Vec2::new(width, height),
                                    Sense::click_and_drag(),
                                );
                                let painter = ui.painter_at(rect);
                                painter.rect(
                                    rect,
                                    8.0,
                                    theme::RAIL,
                                    Stroke::new(1.0, theme::BORDER),
                                    egui::StrokeKind::Inside,
                                );
                                let origin = rect.left() + 65.0;
                                let second_step = timeline_tick_step(zoom);
                                let visible = painter.clip_rect();
                                self.timeline_drop = Some((rect.intersect(visible), origin, zoom));
                                let first =
                                    ((visible.left() - origin).max(0.0) / zoom / second_step)
                                        .floor() as u32;
                                let last =
                                    ((visible.right() - origin).max(0.0) / zoom / second_step)
                                        .ceil() as u32;
                                let show_tracks = !self.timeline().clips().is_empty()
                                    || !self.editor.metadata().audio_items.is_empty()
                                    || egui::DragAndDrop::payload::<SourceId>(ctx).is_some()
                                    || ui.input(|i| !i.raw.hovered_files.is_empty());
                                if show_tracks {
                                    let ruler_bg = Rect::from_min_max(
                                        rect.min,
                                        Pos2::new(rect.right(), rect.top() + 26.0),
                                    );
                                    painter.rect_filled(
                                        ruler_bg,
                                        egui::CornerRadius {
                                            nw: 8,
                                            ne: 8,
                                            sw: 0,
                                            se: 0,
                                        },
                                        theme::SURFACE_SUBTLE,
                                    );
                                    painter.line_segment(
                                        [
                                            Pos2::new(rect.left(), rect.top() + 26.0),
                                            Pos2::new(rect.right(), rect.top() + 26.0),
                                        ],
                                        Stroke::new(1.0, theme::BORDER),
                                    );
                                    painter.line_segment(
                                        [
                                            Pos2::new(origin - 1.0, rect.top() + 26.0),
                                            Pos2::new(origin - 1.0, rect.bottom()),
                                        ],
                                        Stroke::new(1.0, theme::BORDER),
                                    );
                                    for n in first..=last {
                                        let seconds = n as f32 * second_step;
                                        let x = origin + seconds * zoom;
                                        painter.line_segment(
                                            [
                                                Pos2::new(x, rect.top() + 17.0),
                                                Pos2::new(x, rect.top() + 26.0),
                                            ],
                                            Stroke::new(1.0, theme::BORDER_STRONG),
                                        );
                                        painter.line_segment(
                                            [
                                                Pos2::new(x, rect.top() + 27.0),
                                                Pos2::new(x, rect.bottom()),
                                            ],
                                            Stroke::new(
                                                1.0,
                                                Color32::from_rgba_unmultiplied(255, 255, 255, 7),
                                            ),
                                        );
                                        let mid_x = x + (second_step * 0.5) * zoom;
                                        if second_step * zoom >= 64.0 && mid_x < rect.right() {
                                            painter.line_segment(
                                                [
                                                    Pos2::new(mid_x, rect.top() + 21.0),
                                                    Pos2::new(mid_x, rect.top() + 26.0),
                                                ],
                                                Stroke::new(1.0, theme::BORDER),
                                            );
                                        }
                                        painter.text(
                                            Pos2::new(x + 5.0, rect.top() + 12.0),
                                            Align2::LEFT_CENTER,
                                            ruler_time(f64::from(seconds), second_step),
                                            FontId::monospace(10.5),
                                            theme::MUTED,
                                        );
                                    }
                                    // Compact rounded V1 / A1 track badge pills.
                                    for (tag, y_center) in
                                        [("V1", rect.top() + 56.0), ("A1", rect.top() + 104.0)]
                                    {
                                        let pill = Rect::from_center_size(
                                            Pos2::new(rect.left() + 32.0, y_center),
                                            Vec2::new(32.0, 20.0),
                                        );
                                        painter.rect(
                                            pill,
                                            5.0,
                                            theme::SURFACE_SUBTLE,
                                            Stroke::new(1.0, theme::BORDER),
                                            egui::StrokeKind::Inside,
                                        );
                                        painter.text(
                                            pill.center(),
                                            Align2::CENTER_CENTER,
                                            tag,
                                            FontId::new(
                                                10.5,
                                                egui::FontFamily::Name("ui-semibold".into()),
                                            ),
                                            theme::MUTED,
                                        );
                                    }
                                }
                                if let Some(id) = response.dnd_release_payload::<SourceId>()
                                    && let Some(pointer) = ui.input(|i| i.pointer.latest_pos())
                                {
                                    self.add_at(
                                        vec![*id],
                                        Some(f64::from((pointer.x - origin) / zoom).max(0.0)),
                                    );
                                }
                                let clips = self.timeline().clips().to_vec();
                                let mut over_clip = false;
                                for clip in clips {
                                    let x = origin + clip.timeline_start as f32 * zoom;
                                    let w = (clip.duration() as f32 * zoom).max(3.0);
                                    let video = Rect::from_min_size(
                                        Pos2::new(x, rect.top() + 31.0),
                                        Vec2::new(w, 50.0),
                                    );
                                    let audio = Rect::from_min_size(
                                        Pos2::new(x, rect.top() + 85.0),
                                        Vec2::new(w, 38.0),
                                    );
                                    let separated = self
                                        .editor
                                        .metadata()
                                        .adjustments
                                        .get(&clip.id)
                                        .is_some_and(|a| a.audio_separated);
                                    let linked = if separated { video } else { video.union(audio) };
                                    if !linked.intersects(visible)
                                        && self
                                            .drag
                                            .as_ref()
                                            .is_none_or(|drag| drag.clip != clip.id)
                                    {
                                        continue;
                                    }
                                    if clip.id == ClipId(1) {
                                        self.controls.insert("first-clip", linked);
                                    }
                                    let selected = self.selected_audio.is_none()
                                        && self.selected == Some(clip.id);
                                    let source = self
                                        .editor
                                        .metadata()
                                        .sources
                                        .iter()
                                        .find(|s| s.id == clip.source)
                                        .cloned();
                                    painter.rect_filled(
                                        video,
                                        4.0,
                                        if selected {
                                            theme::SELECTED
                                        } else {
                                            theme::SURFACE
                                        },
                                    );
                                    if let Some(source) = &source {
                                        self.paint_filmstrip(
                                            &painter, video, visible, &clip, source, zoom,
                                        );
                                    }
                                    if !separated {
                                        painter.rect_filled(audio, 4.0, theme::AUDIO);
                                    }
                                    if selected {
                                        painter.rect_stroke(
                                            linked.expand(0.5),
                                            7.0,
                                            Stroke::new(1.5, theme::ACCENT.gamma_multiply(0.85)),
                                            egui::StrokeKind::Inside,
                                        );
                                    }
                                    if selected && video.width() >= 20.0 {
                                        let hovered_clip = ui.rect_contains_pointer(linked);
                                        let grip_t = ui.ctx().animate_bool_with_time(
                                            ui.id().with(("clip-grip", clip.id.0)),
                                            hovered_clip
                                                || self
                                                    .drag
                                                    .as_ref()
                                                    .is_some_and(|d| d.clip == clip.id),
                                            0.12,
                                        );
                                        let gw = 6.0 + 3.0 * grip_t;
                                        for (is_left, gx) in
                                            [(true, video.left()), (false, video.right() - gw)]
                                        {
                                            let handle = Rect::from_min_size(
                                                Pos2::new(gx, linked.top()),
                                                Vec2::new(gw, linked.height()),
                                            );
                                            let corner = if is_left {
                                                egui::CornerRadius {
                                                    nw: 6,
                                                    sw: 6,
                                                    ne: 0,
                                                    se: 0,
                                                }
                                            } else {
                                                egui::CornerRadius {
                                                    nw: 0,
                                                    sw: 0,
                                                    ne: 6,
                                                    se: 6,
                                                }
                                            };
                                            painter.rect_filled(
                                                handle,
                                                corner,
                                                theme::ACCENT.gamma_multiply(0.28 + 0.45 * grip_t),
                                            );
                                            painter.line_segment(
                                                [
                                                    Pos2::new(
                                                        handle.center().x,
                                                        handle.center().y - 10.0,
                                                    ),
                                                    Pos2::new(
                                                        handle.center().x,
                                                        handle.center().y + 10.0,
                                                    ),
                                                ],
                                                Stroke::new(
                                                    2.0,
                                                    Color32::WHITE
                                                        .gamma_multiply(0.65 + 0.35 * grip_t),
                                                ),
                                            );
                                        }
                                    }
                                    // Translucent floating dark filename pill instead of a full black stripe.
                                    let cp = painter.with_clip_rect(video.intersect(visible));
                                    let clip_title =
                                        source.as_ref().map(|s| s.name()).unwrap_or_default();
                                    if !clip_title.is_empty() && video.width() > 36.0 {
                                        let title_galley = ui.fonts_mut(|f| {
                                            f.layout_no_wrap(
                                                clip_title,
                                                FontId::new(
                                                    11.0,
                                                    egui::FontFamily::Name("ui-semibold".into()),
                                                ),
                                                theme::TEXT,
                                            )
                                        });
                                        let pill_w = (title_galley.size().x + 12.0)
                                            .min(video.width() - 18.0);
                                        let pill = Rect::from_min_size(
                                            video.min + Vec2::new(8.0, 5.0),
                                            Vec2::new(pill_w.max(16.0), 17.0),
                                        );
                                        cp.rect(
                                            pill,
                                            4.5,
                                            Color32::from_rgba_unmultiplied(8, 10, 14, 195),
                                            Stroke::new(
                                                1.0,
                                                Color32::from_rgba_unmultiplied(255, 255, 255, 24),
                                            ),
                                            egui::StrokeKind::Inside,
                                        );
                                        cp.with_clip_rect(pill.shrink2(Vec2::new(5.0, 0.0)))
                                            .galley(
                                                Pos2::new(
                                                    pill.left() + 6.0,
                                                    pill.center().y - title_galley.rect.center().y,
                                                ),
                                                title_galley,
                                                theme::TEXT,
                                            );
                                    }
                                    if !separated
                                        && let Some(peaks) = self.waveforms.get(&clip.source)
                                        && !peaks.is_empty()
                                    {
                                        let adjustment = self
                                            .editor
                                            .metadata()
                                            .adjustments
                                            .get(&clip.id)
                                            .cloned()
                                            .unwrap_or_default();
                                        paint_waveform(
                                            &painter,
                                            audio,
                                            visible,
                                            peaks,
                                            clip.source_in,
                                            zoom,
                                            adjustment.gain_db,
                                            adjustment.muted,
                                        );
                                    }
                                    let interaction = ui.interact(
                                        linked,
                                        ui.id().with(("clip", clip.id.0)),
                                        Sense::click_and_drag(),
                                    );
                                    if interaction.has_focus() {
                                        self.timeline_focus = Some((interaction.id, clip.id));
                                        ui.memory_mut(|m| {
                                            m.set_focus_lock_filter(
                                                interaction.id,
                                                egui::EventFilter {
                                                    horizontal_arrows: true,
                                                    ..Default::default()
                                                },
                                            );
                                        });
                                        painter.rect_stroke(
                                            linked.shrink(3.0),
                                            2.0,
                                            Stroke::new(1.5, Color32::WHITE),
                                            egui::StrokeKind::Inside,
                                        );
                                    }
                                    interaction.widget_info(|| {
                                        egui::WidgetInfo::selected(
                                            egui::WidgetType::SelectableLabel,
                                            ui.is_enabled(),
                                            self.selected == Some(clip.id),
                                            format!(
                                                "{}, {}, {} on timeline, in {}, out {}",
                                                source.as_ref().map_or_else(
                                                    || "Recording".into(),
                                                    |s| s.name()
                                                ),
                                                if separated {
                                                    "video"
                                                } else {
                                                    "linked video and audio"
                                                },
                                                time(clip.timeline_start),
                                                time(clip.source_in),
                                                time(clip.source_out)
                                            ),
                                        )
                                    });
                                    over_clip |= interaction.hovered();
                                    if interaction.clicked() {
                                        self.selected_audio = None;
                                        self.selected = Some(clip.id);
                                        let x = interaction
                                            .interact_pointer_pos()
                                            .map_or(linked.left(), |p| p.x);
                                        self.click_clip(&clip, linked, x, zoom, true);
                                    }
                                    if interaction.drag_started() {
                                        self.selected_audio = None;
                                        self.stepping = None;
                                        let new_selection =
                                            self.library_preview || self.selected != Some(clip.id);
                                        let preview_source = if new_selection {
                                            clip.source_in
                                        } else {
                                            clip.source_in + self.playhead - clip.timeline_start
                                        };
                                        if new_selection {
                                            self.playhead = clip.timeline_start;
                                        }
                                        self.selected = Some(clip.id);
                                        self.library_preview = false;
                                        self.playing = false;
                                        let px = ui
                                            .input(|i| i.pointer.press_origin())
                                            .map_or(linked.center().x, |p| p.x);
                                        let mode = clip_drag_mode(linked, px);
                                        self.drag = Some(Drag {
                                            base: self.editor.timeline().clone(),
                                            clip: clip.id,
                                            start: clip.timeline_start,
                                            mode,
                                            source_in: clip.source_in,
                                            source_out: clip.source_out,
                                            pointer_x: px,
                                            playhead: self.playhead,
                                            preview_source,
                                        });
                                    }
                                    if interaction.dragged()
                                        && let (Some(drag), Some(source)) = (&self.drag, &source)
                                    {
                                        let delta = f64::from(
                                            (interaction
                                                .interact_pointer_pos()
                                                .map_or(drag.pointer_x, |p| p.x)
                                                - drag.pointer_x)
                                                / zoom,
                                        );
                                        let frame = source.rate.frame_seconds();
                                        let mut preview = Editor::new(drag.base.clone()).unwrap();
                                        let command = match drag.mode {
                                            1 => Command::PreviewTrim {
                                                clip: drag.clip,
                                                start: (drag.source_in
                                                    + (delta / frame).round_ties_even() * frame)
                                                    .clamp(0.0, drag.source_out - frame),
                                                end: drag.source_out,
                                                source_duration: source.duration,
                                                rate: source.rate,
                                            },
                                            2 => Command::PreviewTrim {
                                                clip: drag.clip,
                                                start: drag.source_in,
                                                end: (drag.source_out
                                                    + (delta / frame).round_ties_even() * frame)
                                                    .clamp(drag.source_in + frame, source.duration),
                                                source_duration: source.duration,
                                                rate: source.rate,
                                            },
                                            _ => Command::Move {
                                                clip: drag.clip,
                                                position: drag.start + delta,
                                                rate: source.rate,
                                                snap: 8.0 / f64::from(zoom),
                                            },
                                        };
                                        if preview.apply(command).is_ok() {
                                            let retained = preview
                                                .timeline()
                                                .clips()
                                                .iter()
                                                .find(|c| c.id == drag.clip)
                                                .unwrap();
                                            self.playhead = retained.timeline_start
                                                + drag.preview_source.clamp(
                                                    retained.source_in,
                                                    (retained.source_out - frame)
                                                        .max(retained.source_in),
                                                )
                                                - retained.source_in;
                                            self.preview_timeline =
                                                Some(preview.timeline().clone());
                                            self.request_key.clear();
                                        }
                                    }
                                    if interaction.drag_stopped() {
                                        if let (Some(preview), Some(drag), Some(source)) = (
                                            self.preview_timeline.take(),
                                            self.drag.take(),
                                            source.as_ref(),
                                        ) && preview != drag.base
                                        {
                                            let retained = preview
                                                .clips()
                                                .iter()
                                                .find(|c| c.id == drag.clip)
                                                .unwrap();
                                            let command = if drag.mode == 0 {
                                                Command::Replace {
                                                    clips: preview.clips().to_vec(),
                                                }
                                            } else {
                                                Command::Trim {
                                                    clip: drag.clip,
                                                    start: retained.source_in,
                                                    end: retained.source_out,
                                                    source_duration: source.duration,
                                                    rate: source.rate,
                                                }
                                            };
                                            self.apply(command);
                                            if let Some(retained) = self
                                                .editor
                                                .timeline()
                                                .clips()
                                                .iter()
                                                .find(|c| c.id == drag.clip)
                                            {
                                                self.playhead = retained.timeline_start
                                                    + drag.preview_source.clamp(
                                                        retained.source_in,
                                                        (retained.source_out
                                                            - source.rate.frame_seconds())
                                                        .max(retained.source_in),
                                                    )
                                                    - retained.source_in;
                                                self.request_key.clear();
                                            }
                                        }
                                        self.drag = None;
                                    }
                                    let keyboard = self.selected_audio.is_none()
                                        && self.selected == Some(clip.id)
                                        && !self.library_preview
                                        && (interaction.has_focus() || !ctx.wants_keyboard_input())
                                        && ctx.input(|i| {
                                            i.modifiers.shift && i.key_pressed(egui::Key::F10)
                                        });
                                    if interaction.secondary_clicked() || keyboard {
                                        self.prepare_clip_menu(&clip, false);
                                    }
                                    let menu_id = egui::Popup::default_response_id(&interaction);
                                    let menu = clip_actions::context_menu(
                                        &interaction,
                                        keyboard,
                                        &mut self.keyboard_menu,
                                    );
                                    let restore_menu_focus = egui::Popup::is_id_open(ctx, menu_id)
                                        && ctx.input(|i| i.key_pressed(egui::Key::Escape));
                                    menu.show(|ui| {
                                        self.selected_audio = None;
                                        self.selected = Some(clip.id);
                                        if let Some(hl_info) = self
                                            .highlight
                                            .active
                                            .as_ref()
                                            .filter(|a| a.clip_id == clip.id)
                                            .map(|a| (a.selected, a.items.len()))
                                        {
                                            let (sel_idx, hl_count) = hl_info;
                                            if hl_count > 1
                                                && ui
                                                    .button(format!(
                                                        "Dismiss highlight #{}",
                                                        sel_idx + 1
                                                    ))
                                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                    .clicked()
                                            {
                                                self.dismiss_highlight_at(sel_idx);
                                                ui.close();
                                            }
                                            if ui
                                                .button(if hl_count > 1 {
                                                    "Dismiss all highlights"
                                                } else {
                                                    "Dismiss highlight"
                                                })
                                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                .clicked()
                                            {
                                                self.dismiss_highlight();
                                                ui.close();
                                            }
                                            ui.separator();
                                        }
                                        self.clip_edit_menu(ui);
                                        let can_suggest = !self.busy
                                            && self.tools.is_some()
                                            && clip.duration() >= 15.0;
                                        if ui
                                            .add_enabled(
                                                can_suggest,
                                                egui::Button::new("Suggest highlight"),
                                            )
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .on_disabled_hover_text(
                                                "Requires a section of at least 15 seconds",
                                            )
                                            .clicked()
                                        {
                                            self.request_highlight(clip.id, false, false, false);
                                            ui.close();
                                        }
                                        if ui
                                            .add_enabled(
                                                !self.busy && self.tools.is_some(),
                                                egui::Button::new("Export this clip…"),
                                            )
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .on_hover_text(
                                                "Export just this timeline clip as a standalone MP4",
                                            )
                                            .clicked()
                                        {
                                            self.export_single_clip(clip.id);
                                            ui.close();
                                        }
                                        ui.separator();
                                        if !separated
                                            && source.as_ref().is_some_and(|s| !s.audio.is_empty())
                                        {
                                            let separate = ui
                                                .button("Separate audio")
                                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                                            self.controls.insert("separate-audio", separate.rect);
                                            if separate.clicked() {
                                                self.separate_selected_audio();
                                                ui.close();
                                            }
                                        }
                                        if separated
                                            && self.link_audio_button(ui, Some(clip.id), true)
                                        {
                                            ui.close();
                                        }
                                        if ui
                                            .button("Duplicate")
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .clicked()
                                        {
                                            if let Some(source) = &source {
                                                self.apply(Command::Duplicate {
                                                    clip: clip.id,
                                                    rate: source.rate,
                                                });
                                            }
                                            ui.close();
                                        }
                                        if ui
                                            .button("Move earlier")
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .clicked()
                                        {
                                            self.apply(Command::Swap {
                                                clip: clip.id,
                                                direction: -1,
                                            });
                                            ui.close();
                                        }
                                        if ui
                                            .button("Move later")
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .clicked()
                                        {
                                            self.apply(Command::Swap {
                                                clip: clip.id,
                                                direction: 1,
                                            });
                                            ui.close();
                                        }
                                        ui.separator();
                                        if ui
                                            .button(if separated {
                                                "Delete video"
                                            } else {
                                                "Delete"
                                            })
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .clicked()
                                        {
                                            self.apply(Command::Delete { clip: clip.id });
                                            ui.close();
                                        }
                                    });
                                    if restore_menu_focus && !egui::Popup::is_id_open(ctx, menu_id)
                                    {
                                        ctx.memory_mut(|m| m.request_focus(interaction.id));
                                    }
                                    if self.keyboard_menu.is_some_and(|(id, _)| id == menu_id)
                                        && !egui::Popup::is_id_open(ctx, menu_id)
                                    {
                                        self.keyboard_menu = None;
                                    }
                                    // Paint and interact with the suggested highlight overlay
                                    // AFTER the clip body so its draggable start/end handles and
                                    // floating action pill sit above the clip in egui hit-testing.
                                    let highlight_handled = self.paint_highlight_overlay(
                                        ui,
                                        &painter,
                                        &clip,
                                        source.as_ref(),
                                        video,
                                        audio,
                                        separated,
                                        visible,
                                        zoom,
                                    );
                                    over_clip |= highlight_handled;
                                    if self.drag.is_none() && !highlight_handled {
                                        clip_hover_cursor(ui, &interaction);
                                    }
                                }
                                over_clip |= self
                                    .paint_audio_items(ui, &painter, rect, visible, origin, zoom);
                                self.paint_drop_preview(ui, &painter, rect, visible, origin, zoom);
                                // The captured gesture owns the cursor even outside its original
                                // edge or over a neighboring section.
                                if ui.is_enabled()
                                    && let Some(drag) = &self.drag
                                    && ui.input(|i| i.pointer.primary_down())
                                {
                                    ctx.set_cursor_icon(clip_drag_cursor(drag.mode));
                                }
                                if !over_clip
                                    && !self.ignore_scrub_until_release
                                    && (response.clicked()
                                        || response.dragged()
                                        || response.is_pointer_button_down_on())
                                    && self.drag.is_none()
                                    && self.audio_drag.is_none()
                                    && let Some(p) = response.interact_pointer_pos()
                                {
                                    self.library_preview = false;
                                    self.begin_scrub(2);
                                    let target = f64::from((p.x - origin) / zoom)
                                        .clamp(0.0, self.preview_duration());
                                    if target != self.playhead {
                                        self.seek(target);
                                    }
                                }
                                if self.scrub.as_ref().is_some_and(|s| s.owner == 2)
                                    && !ui.input(|i| i.pointer.primary_down())
                                {
                                    self.end_scrub(None);
                                }
                                self.controls.insert(
                                    "ruler",
                                    Rect::from_min_size(
                                        Pos2::new(origin, rect.top()),
                                        Vec2::new(rect.width() - 65.0, 26.0),
                                    ),
                                );
                                if show_tracks {
                                    let x = origin + self.playhead as f32 * zoom;
                                    let mins = (self.playhead / 60.0).floor() as u64;
                                    let secs = self.playhead % 60.0;
                                    let badge_text = format!("{mins:02}:{secs:04.1}");
                                    let badge_galley = ui.fonts_mut(|f| {
                                        f.layout_no_wrap(
                                            badge_text,
                                            FontId::monospace(10.5),
                                            Color32::from_rgb(10, 12, 17),
                                        )
                                    });
                                    let bw = badge_galley.size().x + 10.0;
                                    let bx = (x - bw * 0.5).clamp(
                                        origin - 2.0,
                                        (rect.right() - bw - 2.0).max(origin - 2.0),
                                    );
                                    let badge_rect = Rect::from_min_size(
                                        Pos2::new(bx, rect.top() + 3.0),
                                        Vec2::new(bw, 17.0),
                                    );
                                    painter.line_segment(
                                        [
                                            Pos2::new(x, rect.top() + 19.0),
                                            Pos2::new(x, rect.bottom()),
                                        ],
                                        Stroke::new(1.75, theme::PLAYHEAD),
                                    );
                                    painter.rect_filled(badge_rect, 4.5, theme::PLAYHEAD);
                                    painter.galley(
                                        Pos2::new(
                                            badge_rect.center().x - badge_galley.size().x * 0.5,
                                            badge_rect.center().y - badge_galley.rect.center().y,
                                        ),
                                        badge_galley,
                                        Color32::from_rgb(10, 12, 17),
                                    );
                                }
                            });
                    });
                theme::paint_top_specular(ui.painter(), card.response.rect, 11.0);
            });
    }
}

fn timeline_fit_zoom(viewport_width: f32, duration: f64) -> f32 {
    ((f64::from((viewport_width - 100.0).max(1.0)) / duration.max(5.0)).min(500.0)) as f32
}

fn timeline_tick_step(zoom: f32) -> f32 {
    if zoom > 180.0 {
        0.5
    } else if zoom > 55.0 {
        1.0
    } else if zoom > 12.0 {
        5.0
    } else if zoom > 2.0 {
        30.0
    } else {
        (80.0 / zoom).max(300.0)
    }
}

// Area visibility includes last-frame entries. Only shapes painted this pass
// may cut holes, otherwise a closed popup could leave a hole while idle.
pub(super) fn clip_drag_mode(bounds: Rect, x: f32) -> u8 {
    let edge = 8.0_f32.min(bounds.width() / 3.0);
    if x - bounds.left() < edge {
        1
    } else if bounds.right() - x < edge {
        2
    } else {
        0
    }
}
pub(super) fn clip_drag_cursor(mode: u8) -> egui::CursorIcon {
    if mode != 0 {
        egui::CursorIcon::ResizeHorizontal
    } else {
        egui::CursorIcon::Default
    }
}
pub(super) fn clip_hover_cursor(ui: &egui::Ui, response: &egui::Response) {
    if ui.is_enabled()
        && let Some(pointer) = response.hover_pos()
    {
        ui.ctx()
            .set_cursor_icon(clip_drag_cursor(clip_drag_mode(response.rect, pointer.x)));
    }
}

pub(super) fn waveform_bar_height(peak: f32, gain: f32, half_height: f32) -> f32 {
    let scaled = (peak * gain).max(0.0);
    if scaled <= 0.002 {
        return 0.0;
    }
    let db = 20.0 * scaled.log10();
    let norm = ((db + 54.0) / 54.0).clamp(0.0, 1.0).powf(1.35);
    (norm * half_height).min(half_height)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn paint_waveform(
    painter: &egui::Painter,
    rect: Rect,
    visible: Rect,
    peaks: &[f32],
    source_in: f64,
    zoom: f32,
    gain_db: f64,
    muted: bool,
) {
    let left_x = rect.left().max(visible.left());
    let right_x = rect.right().min(visible.right());
    if right_x <= left_x {
        return;
    }
    let center_y = rect.center().y;
    painter.line_segment(
        [Pos2::new(left_x, center_y), Pos2::new(right_x, center_y)],
        Stroke::new(1.0, theme::BORDER.gamma_multiply(0.55)),
    );
    if muted || peaks.is_empty() {
        return;
    }
    let gain = 10.0_f32.powf(gain_db as f32 / 20.0);
    let half_h = (rect.height() * 0.44).max(4.0);
    let px_step = 2_i32;
    let left = left_x.floor() as i32;
    let right = right_x.ceil() as i32;
    let sec_per_col = f64::from(px_step) / f64::from(zoom);
    for pixel in (left..right).step_by(px_step as usize) {
        let x = pixel as f32;
        let t0 = source_in + f64::from(x - rect.left()) / f64::from(zoom);
        let peak = sample_waveform_peak(peaks, t0, t0 + sec_per_col);
        let h = waveform_bar_height(peak, gain, half_h);
        if h >= 0.75 {
            painter.rect_filled(
                Rect::from_min_max(Pos2::new(x, center_y - h), Pos2::new(x + 1.0, center_y + h)),
                0.0,
                theme::WAVE,
            );
        }
    }
}

pub(super) fn sample_waveform_peak(peaks: &[f32], start: f64, end: f64) -> f32 {
    if peaks.is_empty() {
        return 0.0;
    }
    let lo = ((start * 100.0).floor().max(0.0) as usize).min(peaks.len() - 1);
    let hi = ((end * 100.0).ceil().max(0.0) as usize).clamp(lo + 1, peaks.len());
    // Cap inner scan to at most 24 evenly spaced buckets so zoomed-out hour-long
    // clips remain O(width) per frame while still catching local peaks.
    let len = hi - lo;
    let step = (len / 24).max(1);
    let mut best = 0.0_f32;
    let mut idx = lo;
    while idx < hi {
        let v = peaks[idx];
        if v > best {
            best = v;
        }
        idx += step;
    }
    best.min(1.0)
}

fn ruler_time(seconds: f64, step: f32) -> String {
    if step >= 1.0 {
        let total = seconds.max(0.0).round() as u64;
        if total >= 3600 {
            format!(
                "{}:{:02}:{:02}",
                total / 3600,
                (total / 60) % 60,
                total % 60
            )
        } else {
            format!("{:02}:{:02}", total / 60, total % 60)
        }
    } else {
        let tenths = (seconds.max(0.0) * 10.0).round() as u64;
        if tenths.is_multiple_of(10) {
            format!("{:02}:{:02}", tenths / 600, (tenths / 10) % 60)
        } else {
            format!(
                "{:02}:{:02}.{}",
                tenths / 600,
                (tenths / 10) % 60,
                tenths % 10
            )
        }
    }
}

fn zoom_anchored_scroll_x(
    old_scroll_x: f32,
    cursor_local_x: f32,
    old_zoom: f32,
    new_zoom: f32,
    viewport_width: f32,
    content_duration: f64,
) -> f32 {
    const TRACK_GUTTER: f32 = 65.0;
    let anchor_time =
        ((old_scroll_x + cursor_local_x - TRACK_GUTTER) / old_zoom.max(1e-4)).max(0.0);
    let new_content_x = TRACK_GUTTER + anchor_time * new_zoom;
    let new_width = (content_duration as f32 * new_zoom + 100.0).max(viewport_width);
    let max_scroll = (new_width - viewport_width).max(0.0);
    (new_content_x - cursor_local_x).clamp(0.0, max_scroll)
}

#[cfg(test)]
mod timeline_view_tests {
    use super::*;

    #[test]
    fn fitted_zoom_keeps_short_long_and_extreme_sequences_in_view() {
        for width in [320.0, 800.0, 1920.0, 3840.0] {
            for duration in [0.5, 5.0, 180.0, 86_400.0, editor_core::MAX_TIMELINE_SECONDS] {
                let zoom = timeline_fit_zoom(width, duration);
                assert!(zoom.is_finite() && zoom > 0.0 && zoom <= 500.0);
                assert!(duration as f32 * zoom <= width - 99.0);
                let ticks = width / zoom / timeline_tick_step(zoom);
                assert!(ticks.is_finite() && ticks <= width / 50.0 + 1.0);
            }
        }
    }

    #[test]
    fn ctrl_scroll_zoom_keeps_hovered_timestamp_anchored_under_cursor() {
        let old_scroll = 400.0_f32;
        let cursor_x = 500.0_f32;
        let old_zoom = 20.0_f32;
        let new_zoom = 60.0_f32;
        let viewport = 1200.0_f32;
        let duration = 180.0_f64;
        let anchor_before = (old_scroll + cursor_x - 65.0) / old_zoom;
        let new_scroll =
            zoom_anchored_scroll_x(old_scroll, cursor_x, old_zoom, new_zoom, viewport, duration);
        let anchor_after = (new_scroll + cursor_x - 65.0) / new_zoom;
        assert!(
            (anchor_after - anchor_before).abs() < 1e-3,
            "Expected hovered timestamp {anchor_before:.3}s to stay under cursor, got {anchor_after:.3}s"
        );
    }
}
