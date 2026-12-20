use super::*;

impl EditorApp {
    pub(super) fn inspector(&mut self, ctx: &egui::Context) {
        for control in [
            "audio-mute",
            "audio-volume",
            "framing-mode",
            "recording-interpretation",
            "inspector-separate-audio",
            "link-audio",
            "inspector-audio",
            "inspector-framing",
            "inspector-color",
            "export-settings",
            "trim-reset",
            "trim-in",
            "trim-out",
        ] {
            self.controls.remove(control);
        }
        // Keep self.settings synchronized with the Export inspector tab.
        if self.settings && self.inspector_tab != 3 {
            self.inspector_tab = 3;
        } else if !self.settings && self.inspector_tab == 3 {
            self.inspector_tab = 0;
        }
        egui::SidePanel::right("inspector-graphite")
            .frame(theme::canvas_gutter(egui::Margin {
                left: 0,
                right: 8,
                top: 8,
                bottom: 8,
            }))
            .resizable(true)
            .default_width(272.0)
            .width_range(248.0..=360.0)
            .show(ctx, |ui| {
                let card = theme::studio_card_frame(egui::Margin::same(11)).show(ui, |ui| {
                    ui.set_min_height(ui.available_height());
                    if self.busy && !self.exporting {
                        ui.disable();
                    }

                    // Gliding 4-tab Segmented Control: [ Trim | Audio | Video | Export ]
                    let (clicked_tab, tab_rects) = theme::segmented_tabs(
                        ui,
                        egui::Id::new("inspector-seg-tabs"),
                        self.inspector_tab,
                        &["Trim", "Audio", "Video", "Export"],
                    );
                    if let Some(r) = tab_rects.first().copied() {
                        self.controls.insert("inspector-trim", r);
                    }
                    if let Some(r) = tab_rects.get(1).copied() {
                        self.controls.insert("inspector-audio", r);
                    }
                    if let Some(r) = tab_rects.get(2).copied() {
                        self.controls.insert("inspector-framing", r);
                        self.controls.insert("inspector-color", r);
                    }
                    if let Some(r) = tab_rects.get(3).copied() {
                        self.controls.insert("export-settings", r);
                    }
                    if let Some(idx) = clicked_tab {
                        self.inspector_tab = idx;
                        self.settings = idx == 3;
                    }
                    ui.add_space(10.0);

                    egui::ScrollArea::vertical().show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 8.0;
                        let mut pending_adjustment: Option<(ClipId, bool, ClipSettings)> = None;
                        let mut pending_interpretation: Option<(SourceId, SourceInterpretation)> =
                            None;
                        let mut output = self.editor.metadata().output.clone();
                        let original_output = output.clone();
                        let recording = if self.library_preview {
                            self.library_selected
                        } else {
                            self.selected_clip().map(|c| c.source)
                        };
                        let clip_opt = if !self.library_preview {
                            self.selected_clip()
                        } else {
                            None
                        };
                        let source_opt = clip_opt.as_ref().and_then(|clip| {
                            self.editor
                                .metadata()
                                .sources
                                .iter()
                                .find(|s| s.id == clip.source)
                                .cloned()
                        });
                        let independent_audio = self.selected_audio.is_some();
                        let mut adjustment = clip_opt.as_ref().map(|clip| {
                            if let Some(id) = self.selected_audio {
                                self.editor
                                    .metadata()
                                    .audio_items
                                    .iter()
                                    .find(|a| a.clip.id == id)
                                    .map(|a| a.settings.clone())
                                    .unwrap_or_default()
                            } else {
                                self.editor
                                    .metadata()
                                    .adjustments
                                    .get(&clip.id)
                                    .cloned()
                                    .unwrap_or_default()
                            }
                        });
                        let previous_adjustment = adjustment.clone();

                        match self.inspector_tab {
                            // ── Tab 0: Trim ────────────────────────────────────
                            0 => {
                                if let Some(clip) = &clip_opt {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            egui::RichText::new("Trim Range")
                                                .font(FontId::new(
                                                    13.5,
                                                    egui::FontFamily::Name("ui-semibold".into()),
                                                ))
                                                .color(theme::TEXT),
                                        )
                                        .on_hover_text(format!(
                                            "Timeline position: {}",
                                            time(clip.timeline_start)
                                        ));
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if let Some(source) = &source_opt {
                                                    let can_reset = clip.source_in != 0.0
                                                        || clip.source_out != source.duration;
                                                    let reset = ui
                                                        .add_enabled_ui(can_reset, |ui| {
                                                            theme::studio_button(
                                                                ui,
                                                                theme::ButtonTone::Ghost,
                                                                None,
                                                                None,
                                                                "Reset",
                                                                Vec2::new(48.0, 22.0),
                                                                22.0,
                                                            )
                                                        })
                                                        .inner
                                                        .on_hover_text("Restore the full recording");
                                                    self.controls.insert("trim-reset", reset.rect);
                                                    if reset.clicked() {
                                                        self.trim(
                                                            Some(0.0),
                                                            Some(source.duration),
                                                        );
                                                    }
                                                }
                                            },
                                        );
                                    });

                                    // 2-column recessed IN / OUT boxes (strict 50/50 columns, zero overflow).
                                    let mut start = clip.source_in;
                                    let mut end = clip.source_out;
                                    let col_w = ((ui.available_width() - 8.0) * 0.5).max(86.0);
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 8.0;
                                        ui.allocate_ui_with_layout(
                                            Vec2::new(col_w, 48.0),
                                            egui::Layout::top_down(egui::Align::Center),
                                            |ui| {
                                                egui::Frame::new()
                                                    .fill(theme::RAIL)
                                                    .stroke(Stroke::new(1.0, theme::BORDER))
                                                    .corner_radius(egui::CornerRadius::same(8))
                                                    .inner_margin(egui::Margin::symmetric(6, 6))
                                                    .show(ui, |ui| {
                                                        ui.set_width((col_w - 14.0).max(56.0));
                                                        ui.spacing_mut().item_spacing.y = 3.0;
                                                        let lbl = ui.label(
                                                            egui::RichText::new("IN")
                                                                .size(10.0)
                                                                .color(theme::MUTED),
                                                        );
                                                        let resp = trim_input(
                                                            ui,
                                                            &mut start,
                                                            ("trim-in", clip.id.0),
                                                            lbl.id,
                                                        );
                                                        self.controls.insert("trim-in", resp.rect);
                                                        if resp.changed() {
                                                            self.trim(Some(start), None);
                                                        }
                                                    });
                                            },
                                        );
                                        ui.allocate_ui_with_layout(
                                            Vec2::new(col_w, 48.0),
                                            egui::Layout::top_down(egui::Align::Center),
                                            |ui| {
                                                egui::Frame::new()
                                                    .fill(theme::RAIL)
                                                    .stroke(Stroke::new(1.0, theme::BORDER))
                                                    .corner_radius(egui::CornerRadius::same(8))
                                                    .inner_margin(egui::Margin::symmetric(6, 6))
                                                    .show(ui, |ui| {
                                                        ui.set_width((col_w - 14.0).max(56.0));
                                                        ui.spacing_mut().item_spacing.y = 3.0;
                                                        let lbl = ui.label(
                                                            egui::RichText::new("OUT")
                                                                .size(10.0)
                                                                .color(theme::MUTED),
                                                        );
                                                        let resp = trim_input(
                                                            ui,
                                                            &mut end,
                                                            ("trim-out", clip.id.0),
                                                            lbl.id,
                                                        );
                                                        self.controls.insert("trim-out", resp.rect);
                                                        if resp.changed() {
                                                            self.trim(None, Some(end));
                                                        }
                                                    });
                                            },
                                        );
                                    });

                                    // 2-column Before / After quick-trim icon pair
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 8.0;
                                        if ui
                                            .add_enabled_ui(self.can_trim_selected(true), |ui| {
                                                theme::studio_button(
                                                    ui,
                                                    theme::ButtonTone::Soft,
                                                    Some(icons::Icon::TrimBefore),
                                                    None,
                                                    "Before",
                                                    Vec2::new(col_w, 28.0),
                                                    28.0,
                                                )
                                            })
                                            .inner
                                            .on_hover_text("Trim before the playhead (Q)")
                                            .clicked()
                                        {
                                            self.quick_trim(true);
                                        }
                                        if ui
                                            .add_enabled_ui(self.can_trim_selected(false), |ui| {
                                                theme::studio_button(
                                                    ui,
                                                    theme::ButtonTone::Soft,
                                                    None,
                                                    Some(icons::Icon::TrimAfter),
                                                    "After",
                                                    Vec2::new(col_w, 28.0),
                                                    28.0,
                                                )
                                            })
                                            .inner
                                            .on_hover_text("Trim after the playhead (W)")
                                            .clicked()
                                        {
                                            self.quick_trim(false);
                                        }
                                    });

                                    // Recessed Clip Length summary pill (exact single-axis optical centering).
                                    let len_w = ui.available_width();
                                    let (len_rect, _) = ui.allocate_exact_size(
                                        Vec2::new(len_w, 30.0),
                                        Sense::hover(),
                                    );
                                    if ui.is_rect_visible(len_rect) {
                                        let p = ui.painter();
                                        let ppp = ui.pixels_per_point();
                                        p.rect(
                                            len_rect,
                                            8.0,
                                            theme::RAIL,
                                            Stroke::new(1.0, theme::BORDER),
                                            egui::StrokeKind::Inside,
                                        );
                                        let cy = len_rect.center().y;
                                        let lbl_font = FontId::proportional(10.5);
                                        let lbl_cap = theme::cap_center_y(ui, lbl_font.clone());
                                        let lbl_g = ui.fonts_mut(|f| {
                                            f.layout_no_wrap(
                                                "CLIP LENGTH".into(),
                                                lbl_font,
                                                theme::MUTED,
                                            )
                                        });
                                        p.galley(
                                            Pos2::new(
                                                ((len_rect.left() + 10.0) * ppp).round() / ppp,
                                                ((cy - lbl_cap) * ppp).round() / ppp,
                                            ),
                                            lbl_g,
                                            theme::MUTED,
                                        );
                                        let val_font = FontId::monospace(12.2);
                                        let val_cap = theme::cap_center_y(ui, val_font.clone());
                                        let val_g = ui.fonts_mut(|f| {
                                            f.layout_no_wrap(
                                                time(clip.duration()),
                                                val_font,
                                                theme::ACCENT_SOFT,
                                            )
                                        });
                                        let val_w = val_g.size().x;
                                        p.galley(
                                            Pos2::new(
                                                ((len_rect.right() - 10.0 - val_w) * ppp).round()
                                                    / ppp,
                                                ((cy - val_cap) * ppp).round() / ppp,
                                            ),
                                            val_g,
                                            theme::ACCENT_SOFT,
                                        );
                                    }

                                    theme::hairline(ui);
                                    let full_w = ui.available_width();
                                    let separated = adjustment
                                        .as_ref()
                                        .is_some_and(|a| a.audio_separated);
                                    if !independent_audio && !separated {
                                        let can_sep = source_opt
                                            .as_ref()
                                            .is_some_and(|s| !s.audio.is_empty());
                                        let separate = ui
                                            .add_enabled_ui(can_sep, |ui| {
                                                theme::studio_button(
                                                    ui,
                                                    theme::ButtonTone::Soft,
                                                    Some(icons::Icon::Waveform),
                                                    None,
                                                    "Separate audio track",
                                                    Vec2::new(full_w, 29.0),
                                                    29.0,
                                                )
                                            })
                                            .inner;
                                        self.controls
                                            .insert("inspector-separate-audio", separate.rect);
                                        if separate.clicked() {
                                            self.separate_selected_audio();
                                            return;
                                        }
                                    } else {
                                        let video = if independent_audio {
                                            self.video_for_selected_audio()
                                        } else {
                                            Some(clip.id)
                                        };
                                        if self.link_audio_button(ui, video, false) {
                                            return;
                                        }
                                    }
                                } else {
                                    ui.label(
                                        egui::RichText::new(
                                            "Select a clip on the timeline to trim.",
                                        )
                                        .size(12.5)
                                        .color(theme::MUTED),
                                    );
                                }
                            }

                            // ── Tab 1: Audio ───────────────────────────────────
                            1 => {
                                if let (Some(clip), Some(adj)) = (&clip_opt, &mut adjustment) {
                                    ui.label(
                                        egui::RichText::new("Audio Track")
                                            .font(FontId::new(
                                                13.5,
                                                egui::FontFamily::Name("ui-semibold".into()),
                                            ))
                                            .color(theme::TEXT),
                                    );
                                    if !adj.audio_separated {
                                        if let Some(source) = &source_opt {
                                            egui::ComboBox::from_label("Track")
                                                .selected_text(
                                                    adj.stream.map_or("Default".into(), |s| {
                                                        format!("Stream {s}")
                                                    }),
                                                )
                                                .show_ui(ui, |ui| {
                                                    ui.selectable_value(
                                                        &mut adj.stream,
                                                        None,
                                                        "Default",
                                                    )
                                                    .on_hover_cursor(
                                                        egui::CursorIcon::PointingHand,
                                                    );
                                                    for stream in &source.audio {
                                                        ui.selectable_value(
                                                            &mut adj.stream,
                                                            Some(stream.index),
                                                            format!(
                                                                "{} · {} ch",
                                                                stream.label, stream.channels
                                                            ),
                                                        )
                                                        .on_hover_cursor(
                                                            egui::CursorIcon::PointingHand,
                                                        );
                                                    }
                                                })
                                                .response
                                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                                        }
                                        let mute = ui
                                            .checkbox(&mut adj.muted, "Mute audio")
                                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                                        self.controls.insert("audio-mute", mute.rect);
                                        let volume = ui
                                            .horizontal(|ui| {
                                                let slider_w =
                                                    (ui.available_width() - 104.0).clamp(64.0, 120.0);
                                                let r = theme::slim_slider(
                                                    ui,
                                                    &mut adj.gain_db,
                                                    -60.0,
                                                    24.0,
                                                    false,
                                                    slider_w,
                                                    "Volume",
                                                );
                                                ui.add(
                                                    egui::DragValue::new(&mut adj.gain_db)
                                                        .range(-60.0..=24.0)
                                                        .speed(0.2)
                                                        .fixed_decimals(1)
                                                        .suffix(" dB"),
                                                );
                                                r
                                            })
                                            .inner;
                                        self.controls.insert("audio-volume", volume.rect);
                                        egui::Frame::new()
                                            .fill(theme::RAIL)
                                            .stroke(Stroke::new(1.0, theme::BORDER))
                                            .corner_radius(egui::CornerRadius::same(8))
                                            .inner_margin(egui::Margin::symmetric(10, 8))
                                            .show(ui, |ui| {
                                                ui.horizontal(|ui| {
                                                    ui.label(
                                                        egui::RichText::new("Fade in")
                                                            .color(theme::SECONDARY),
                                                    );
                                                    ui.with_layout(
                                                        egui::Layout::right_to_left(
                                                            egui::Align::Center,
                                                        ),
                                                        |ui| {
                                                            ui.add(
                                                                egui::DragValue::new(
                                                                    &mut adj.fade_in,
                                                                )
                                                                .range(0.0..=clip.duration())
                                                                .speed(0.05)
                                                                .suffix(" s"),
                                                            );
                                                        },
                                                    );
                                                });
                                                ui.horizontal(|ui| {
                                                    ui.label(
                                                        egui::RichText::new("Fade out")
                                                            .color(theme::SECONDARY),
                                                    );
                                                    ui.with_layout(
                                                        egui::Layout::right_to_left(
                                                            egui::Align::Center,
                                                        ),
                                                        |ui| {
                                                            ui.add(
                                                                egui::DragValue::new(
                                                                    &mut adj.fade_out,
                                                                )
                                                                .range(0.0..=clip.duration())
                                                                .speed(0.05)
                                                                .suffix(" s"),
                                                            );
                                                        },
                                                    );
                                                });
                                            });
                                        if !independent_audio {
                                            let full_w = ui.available_width();
                                            let separate = ui
                                                .add_enabled_ui(
                                                    source_opt
                                                        .as_ref()
                                                        .is_some_and(|s| !s.audio.is_empty()),
                                                    |ui| {
                                                        theme::studio_button(
                                                            ui,
                                                            theme::ButtonTone::Soft,
                                                            Some(icons::Icon::Waveform),
                                                            None,
                                                            "Separate audio track",
                                                            Vec2::new(full_w, 29.0),
                                                            29.0,
                                                        )
                                                    },
                                                )
                                                .inner;
                                            self.controls.insert(
                                                "inspector-separate-audio",
                                                separate.rect,
                                            );
                                            if separate.clicked() {
                                                self.separate_selected_audio();
                                                return;
                                            }
                                        }
                                    }
                                    if independent_audio || adj.audio_separated {
                                        let video = if independent_audio {
                                            self.video_for_selected_audio()
                                        } else {
                                            Some(clip.id)
                                        };
                                        if self.link_audio_button(ui, video, false) {
                                            return;
                                        }
                                    }
                                } else {
                                    ui.label(
                                        egui::RichText::new(
                                            "Select a clip on the timeline to adjust audio.",
                                        )
                                        .size(12.5)
                                        .color(theme::MUTED),
                                    );
                                }
                            }

                            // ── Tab 2: Video (Framing + Recording color) ──────
                            2 => {
                                if !independent_audio
                                    && let Some(adj) = &mut adjustment
                                    && let Some(clip) = &clip_opt
                                {
                                    self.video_fades(ui, clip, adj);
                                }
                                if !independent_audio
                                    && let Some(adj) = &mut adjustment
                                {
                                    ui.label(
                                        egui::RichText::new("Framing")
                                            .font(FontId::new(
                                                13.5,
                                                egui::FontFamily::Name("ui-semibold".into()),
                                            ))
                                            .color(theme::TEXT),
                                    );
                                    let mode = egui::ComboBox::from_id_salt("framing-mode")
                                        .selected_text(format!("{:?}", adj.framing))
                                        .show_ui(ui, |ui| {
                                            ui.selectable_value(&mut adj.framing, Framing::Fit, "Fit")
                                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                                            ui.selectable_value(
                                                &mut adj.framing,
                                                Framing::Fill,
                                                "Fill",
                                            )
                                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                                            ui.selectable_value(
                                                &mut adj.framing,
                                                Framing::Crop,
                                                "Crop",
                                            )
                                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                                        })
                                        .response
                                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                                    self.controls.insert("framing-mode", mode.rect);
                                    egui::ComboBox::from_label("Rotate")
                                        .selected_text(format!("{}°", adj.rotation))
                                        .show_ui(ui, |ui| {
                                            for value in [0, 90, 180, 270] {
                                                ui.selectable_value(
                                                    &mut adj.rotation,
                                                    value,
                                                    format!("{value}°"),
                                                )
                                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                                            }
                                        })
                                        .response
                                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                                    if adj.framing == Framing::Crop {
                                        for (index, label) in
                                            ["Left", "Top", "Width", "Height"].iter().enumerate()
                                        {
                                            ui.add(
                                                egui::Slider::new(&mut adj.crop[index], 0.0..=1.0)
                                                    .text(*label),
                                            );
                                        }
                                    }
                                    theme::hairline(ui);
                                }
                                if self.selected_audio.is_none()
                                    && let Some(source) = recording.and_then(|id| {
                                        self.editor
                                            .metadata()
                                            .sources
                                            .iter()
                                            .find(|s| s.id == id)
                                            .cloned()
                                    })
                                {
                                    ui.label(
                                        egui::RichText::new("Recording Color")
                                            .font(FontId::new(
                                                13.5,
                                                egui::FontFamily::Name("ui-semibold".into()),
                                            ))
                                            .color(theme::TEXT),
                                    )
                                    .on_hover_text(format!(
                                        "{} · {} · {}",
                                        source.transfer, source.primaries, source.matrix
                                    ));
                                    let original_interp = self
                                        .editor
                                        .metadata()
                                        .interpretations
                                        .get(&source.id)
                                        .copied()
                                        .unwrap_or_default();
                                    let mut interpretation = original_interp;
                                    let interpretation_response =
                                        egui::ComboBox::from_id_salt("source-interpretation")
                                            .selected_text(match interpretation {
                                                SourceInterpretation::Auto => "From recording",
                                                SourceInterpretation::Sdr709 => "SDR Rec.709",
                                                SourceInterpretation::Srgb => "SDR sRGB",
                                                SourceInterpretation::Pq2020 => {
                                                    "HDR PQ / Rec.2020"
                                                }
                                                SourceInterpretation::Hlg2020 => {
                                                    "HDR HLG / Rec.2020"
                                                }
                                            })
                                            .show_ui(ui, |ui| {
                                                for (value, label) in [
                                                    (SourceInterpretation::Auto, "From recording"),
                                                    (SourceInterpretation::Sdr709, "SDR Rec.709"),
                                                    (SourceInterpretation::Srgb, "SDR sRGB"),
                                                    (
                                                        SourceInterpretation::Pq2020,
                                                        "HDR PQ / Rec.2020",
                                                    ),
                                                    (
                                                        SourceInterpretation::Hlg2020,
                                                        "HDR HLG / Rec.2020",
                                                    ),
                                                ] {
                                                    ui.selectable_value(
                                                        &mut interpretation,
                                                        value,
                                                        label,
                                                    )
                                                    .on_hover_cursor(
                                                        egui::CursorIcon::PointingHand,
                                                    );
                                                }
                                            })
                                            .response
                                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                                    self.controls.insert(
                                        "recording-interpretation",
                                        interpretation_response.rect,
                                    );
                                    if interpretation != original_interp {
                                        pending_interpretation = Some((source.id, interpretation));
                                    }
                                    if source.transfer == "unknown"
                                        || source.primaries == "unknown"
                                        || source.matrix == "unknown"
                                    {
                                        ui.label(
                                            egui::RichText::new("Color metadata missing")
                                                .size(12.0)
                                                .color(theme::SUGGEST_TEXT),
                                        )
                                        .on_hover_text("Unspecified metadata uses SDR Rec.709 for YUV or sRGB for RGB. Choose an interpretation if the recording was made differently.");
                                    }
                                    if source.hdr() && source.primaries != "bt2020" {
                                        ui.label(
                                            egui::RichText::new("Conflicting HDR metadata")
                                                .size(12.0)
                                                .color(theme::SUGGEST_TEXT),
                                        )
                                        .on_hover_text("HDR transfer and color primaries disagree. Confirm the intended interpretation.");
                                    }
                                } else if clip_opt.is_none() {
                                    ui.label(
                                        egui::RichText::new("Import a clip to edit video settings.")
                                            .size(12.5)
                                            .color(theme::MUTED),
                                    );
                                }
                            }

                            // ── Tab 3: Export settings ─────────────────────────
                            _ => {
                                ui.label(
                                    egui::RichText::new("Export Settings")
                                        .font(FontId::new(
                                            13.5,
                                            egui::FontFamily::Name("ui-semibold".into()),
                                        ))
                                        .color(theme::TEXT),
                                );
                                if output.profile == ColorProfile::Hdr10 {
                                    let display =
                                        self.playback.as_ref().and_then(|p| p.status().display);
                                    let state = match display {
                                        Some(display) if display.hdr_active => {
                                            "Windows HDR is active on the preview display"
                                        }
                                        Some(display) if display.state_known => {
                                            "Windows HDR is inactive on the preview display"
                                        }
                                        _ => "Display HDR state unavailable",
                                    };
                                    ui.checkbox(&mut self.hdr_preview, "HDR preview")
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .on_hover_text(format!(
                                            "{state}. Uses tone-mapped SDR when Windows HDR is inactive or the preview uses software rendering."
                                        ));
                                }
                                ui.horizontal(|ui| {
                                    ui.label(egui::RichText::new("Size").color(theme::SECONDARY));
                                    ui.add(
                                        egui::DragValue::new(&mut output.width)
                                            .range(2..=16384)
                                            .speed(2),
                                    );
                                    ui.label("×");
                                    ui.add(
                                        egui::DragValue::new(&mut output.height)
                                            .range(2..=16384)
                                            .speed(2),
                                    );
                                });
                                egui::ComboBox::from_label("Frame rate")
                                    .selected_text(output.rate.rational())
                                    .show_ui(ui, |ui| {
                                        for rate in [
                                            "24/1",
                                            "25/1",
                                            "30/1",
                                            "30000/1001",
                                            "50/1",
                                            "60/1",
                                            "60000/1001",
                                            "120/1",
                                        ] {
                                            let value = editor_core::FrameRate::parse(rate).unwrap();
                                            ui.selectable_value(&mut output.rate, value, rate)
                                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                                        }
                                    })
                                    .response
                                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                                egui::ComboBox::from_label("Color")
                                    .selected_text(match output.profile {
                                        ColorProfile::Sdr => "SDR",
                                        ColorProfile::Hdr10 => "HDR10",
                                    })
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(
                                            &mut output.profile,
                                            ColorProfile::Sdr,
                                            "SDR · Rec.709",
                                        )
                                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                                        ui.selectable_value(
                                            &mut output.profile,
                                            ColorProfile::Hdr10,
                                            "HDR10 · PQ / Rec.2020",
                                        )
                                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                                    })
                                    .response
                                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                                egui::ComboBox::from_label("Codec")
                                    .selected_text(match output.codec {
                                        Codec::Av1 => "AV1",
                                        Codec::Hevc => "HEVC",
                                        Codec::H264 => "H.264",
                                    })
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(&mut output.codec, Codec::Av1, "AV1")
                                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                                        ui.selectable_value(&mut output.codec, Codec::Hevc, "HEVC")
                                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                                        if output.profile == ColorProfile::Sdr {
                                            ui.selectable_value(
                                                &mut output.codec,
                                                Codec::H264,
                                                "H.264",
                                            )
                                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                                        }
                                    })
                                    .response
                                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                                if output.profile == ColorProfile::Hdr10
                                    && output.codec == Codec::H264
                                {
                                    output.codec = Codec::Hevc;
                                }
                                ui.checkbox(&mut output.gpu, "NVIDIA GPU encoding")
                                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                                ui.horizontal(|ui| {
                                    let mut q = f64::from(output.quality);
                                    let slider_w =
                                        (ui.available_width() - 104.0).clamp(64.0, 120.0);
                                    if theme::slim_slider(
                                        ui,
                                        &mut q,
                                        0.0,
                                        51.0,
                                        false,
                                        slider_w,
                                        "Quality",
                                    )
                                    .on_hover_text(
                                        "Lower values preserve more detail and create larger files.",
                                    )
                                    .changed()
                                    {
                                        output.quality = q.round().clamp(0.0, 51.0) as u32;
                                    }
                                    ui.add(egui::DragValue::new(&mut output.quality).range(0..=51));
                                    ui.label(
                                        egui::RichText::new("Quality")
                                            .small()
                                            .color(theme::SECONDARY),
                                    );
                                });
                            }
                        }

                        if let (Some(clip), Some(adj), Some(prev)) =
                            (clip_opt, adjustment, previous_adjustment)
                            && adj != prev
                        {
                            pending_adjustment = Some((clip.id, independent_audio, adj));
                        }

                        if pending_adjustment.is_some()
                            || pending_interpretation.is_some()
                            || output != original_output
                        {
                            let mut metadata = self.editor.metadata().clone();
                            if let Some((clip_id, independent_audio, adjustment)) =
                                pending_adjustment
                            {
                                if independent_audio {
                                    if let Some(item) = metadata
                                        .audio_items
                                        .iter_mut()
                                        .find(|a| a.clip.id == clip_id)
                                    {
                                        item.settings = adjustment;
                                    }
                                } else {
                                    metadata.adjustments.insert(clip_id, adjustment);
                                }
                            }
                            if let Some((source_id, interpretation)) = pending_interpretation {
                                metadata.interpretations.insert(source_id, interpretation);
                            }
                            metadata.output = output;
                            self.metadata(metadata);
                        }
                    });
                });
                theme::paint_top_specular(ui.painter(), card.response.rect, 11.0);
            });
    }
}

impl EditorApp {
    /// Fade from/to black and the crossfade from the previous section.
    fn video_fades(&mut self, ui: &mut egui::Ui, clip: &Clip, adj: &mut ClipSettings) {
        let clips = self.timeline().clips();
        let previous = clips
            .iter()
            .position(|c| c.id == clip.id)
            .and_then(|index| project_store::touching_previous(clips, index))
            .map(Clip::duration);
        ui.label(
            egui::RichText::new("Fades")
                .font(FontId::new(
                    13.5,
                    egui::FontFamily::Name("ui-semibold".into()),
                ))
                .color(theme::TEXT),
        );
        let mut rects = Vec::new();
        egui::Frame::new()
            .fill(theme::RAIL)
            .stroke(Stroke::new(1.0, theme::BORDER))
            .corner_radius(egui::CornerRadius::same(8))
            .inner_margin(egui::Margin::symmetric(10, 8))
            .show(ui, |ui| {
                let mut row = |ui: &mut egui::Ui,
                               label: &str,
                               tip: &str,
                               value: &mut f64,
                               max: f64,
                               enabled: bool| {
                    ui.horizontal(|ui| {
                        ui.add_enabled(
                            enabled,
                            egui::Label::new(egui::RichText::new(label).color(theme::SECONDARY)),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let response = ui
                                .add_enabled(
                                    enabled,
                                    egui::DragValue::new(value)
                                        .range(0.0..=max.max(0.0))
                                        .speed(0.05)
                                        .suffix(" s"),
                                )
                                .on_hover_text(tip)
                                .on_disabled_hover_text(tip);
                            rects.push(response.rect);
                        });
                    });
                };
                row(
                    ui,
                    "Fade in from black",
                    "Fades the picture in from black at the start of this section",
                    &mut adj.video_fade_in,
                    clip.duration(),
                    true,
                );
                row(
                    ui,
                    "Fade out to black",
                    "Fades the picture out to black at the end of this section",
                    &mut adj.video_fade_out,
                    clip.duration(),
                    true,
                );
                row(
                    ui,
                    "Crossfade from previous",
                    if previous.is_some() {
                        "Blends from the previous section, centered on the cut. It replaces this section's fade in and audio fade in."
                    } else {
                        "Place this section directly after another section to crossfade"
                    },
                    &mut adj.crossfade_in,
                    previous.map_or(0.0, |p| {
                        p.min(clip.duration())
                            .min(project_store::MAX_CROSSFADE_SECONDS)
                    }),
                    previous.is_some(),
                );
            });
        for (key, rect) in ["video-fade-in", "video-fade-out", "crossfade-in"]
            .into_iter()
            .zip(rects)
        {
            self.controls.insert(key, rect);
        }
    }
}

pub(super) fn trim_input(
    ui: &mut egui::Ui,
    value: &mut f64,
    id: (&'static str, u64),
    label: egui::Id,
) -> egui::Response {
    let original = *value;
    let w = ui.available_width().clamp(72.0, 128.0);
    ui.push_id(id, |ui| {
        ui.visuals_mut().button_frame = false;
        ui.visuals_mut().widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
        ui.visuals_mut().widgets.hovered.weak_bg_fill = theme::SURFACE_SUBTLE;
        ui.add_sized(
            Vec2::new(w, 22.0),
            egui::DragValue::new(value)
                .speed(0.01)
                .fixed_decimals(3)
                .suffix(" s")
                .custom_formatter(|v, _| format!("{v:.3}"))
                .custom_parser(move |text| {
                    if text.trim() == format!("{original:.3}") {
                        Some(original)
                    } else {
                        editor_core::parse_timecode(text)
                    }
                }),
        )
    })
    .inner
    .labelled_by(label)
}
