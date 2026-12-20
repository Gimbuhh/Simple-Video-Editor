use super::*;

pub(super) const TRANSITION_NOTICE: &str = "Preparing the crossfade preview";

impl EditorApp {
    fn preview_content_key(
        &self,
        mapped: Option<(ClipId, SourceId, f64)>,
        project_output: &OutputSettings,
        hdr_preview: bool,
    ) -> String {
        let adjustment = mapped
            .and_then(|(id, _, _)| self.editor.metadata().adjustments.get(&id))
            .cloned()
            .unwrap_or_default();
        let source = mapped
            .and_then(|(_, id, _)| {
                self.editor
                    .metadata()
                    .sources
                    .iter()
                    .find(|source| source.id == id)
            })
            .map(|source| {
                source.interpreted(
                    self.editor
                        .metadata()
                        .interpretations
                        .get(&source.id)
                        .copied()
                        .unwrap_or_default(),
                )
            });
        format!(
            "{:?}|{:?}|{:?}|{:?}|{}|{}",
            mapped.map(|(_, source, _)| source),
            source,
            adjustment,
            project_output,
            self.library_preview,
            hdr_preview
        )
    }
    fn effective_preview_output(
        &self,
        mapped: Option<(ClipId, SourceId, f64)>,
        rect: Rect,
        scale: f32,
        software: bool,
        hdr_preview: bool,
    ) -> OutputSettings {
        let base = self.preview_output();
        if !software
            && let Some(tools) = &self.tools
            && let Some((clip_id, source_id, _)) = mapped
            && let Some(source) = self
                .editor
                .metadata()
                .sources
                .iter()
                .find(|s| s.id == source_id)
        {
            let interpreted = source.interpreted(
                self.editor
                    .metadata()
                    .interpretations
                    .get(&source_id)
                    .copied()
                    .unwrap_or_default(),
            );
            let adjustment = self
                .editor
                .metadata()
                .adjustments
                .get(&clip_id)
                .cloned()
                .unwrap_or_default();
            let mut check_output = base.clone();
            if !hdr_preview {
                check_output.profile = ColorProfile::Sdr;
            }
            // Native direct preview and adaptive HDR-to-SDR let mpv scale on the
            // GPU to the child HWND size, so resizing never needs a filter reload.
            if media_engine::direct_preview(&interpreted, &adjustment, &check_output)
                || tools.native_hdr_sdr_preview(&interpreted, &adjustment, &check_output)
            {
                return base;
            }
        }
        crate::playback::preview_output(base, rect.width() * scale, rect.height() * scale, software)
    }
    fn preview_key(
        &self,
        mapped: Option<(ClipId, SourceId, f64)>,
        output: &OutputSettings,
        hdr_preview: bool,
    ) -> String {
        self.preview_content_key(mapped, output, hdr_preview)
    }
    pub(super) fn preview(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default()
            .frame(theme::canvas_gutter(egui::Margin::same(8)))
            .show(ctx, |ui| {
                if self.editor.metadata().sources.is_empty() {
                    for key in [
                        "preview",
                        "preview-viewport",
                        "scrubber",
                        "frame-back",
                        "frame-forward",
                        "position-label",
                    ] {
                        self.controls.remove(key);
                    }
                    self.video.layout(0, 0, 1, 1, false);
                    let card = theme::studio_card_frame(egui::Margin::same(24)).show(ui, |ui| {
                        ui.set_min_size(ui.available_size());
                        ui.centered_and_justified(|ui| {
                            ui.vertical_centered(|ui| {
                                ui.spacing_mut().item_spacing.y = 8.0;
                                let (ico_r, _) =
                                    ui.allocate_exact_size(Vec2::splat(38.0), Sense::hover());
                                icons::paint(
                                    ui.painter(),
                                    ico_r.center(),
                                    32.0,
                                    icons::Icon::Film,
                                    theme::MUTED,
                                );
                                ui.label(
                                    egui::RichText::new("Drop a recording to start editing")
                                        .font(FontId::new(
                                            16.0,
                                            egui::FontFamily::Name("ui-semibold".into()),
                                        ))
                                        .color(theme::TEXT),
                                );
                                ui.label(
                                    egui::RichText::new(
                                        "Or press your Stream Deck quick-clip key to catch a Shadowplay replay.",
                                    )
                                    .size(12.8)
                                    .color(theme::SECONDARY),
                                );
                            });
                        });
                    });
                    theme::paint_top_specular(ui.painter(), card.response.rect, 11.0);
                    return;
                }

                // Video Stage Card (obsidian matte with subtle rounded frame)
                let dock_reserve = if ui.available_width() >= 510.0 {
                    82.0
                } else {
                    112.0
                };
                let stage_h = (ui.available_height() - dock_reserve - 8.0).max(80.0);
                let stage_frame = egui::Frame::new()
                    .fill(Color32::from_rgb(4, 5, 7))
                    .stroke(Stroke::new(1.0, theme::BORDER))
                    .corner_radius(egui::CornerRadius::same(11))
                    .inner_margin(egui::Margin::symmetric(10, 6));
                let stage = stage_frame.show(ui, |ui| {
                    ui.set_min_size(Vec2::new(ui.available_width(), stage_h - 12.0));
                    let status = self
                        .playback
                        .as_ref()
                        .map(|p| p.status())
                        .unwrap_or_default();
                    let (mode, detail) = if status.software {
                        ("SDR", "SDR software preview")
                    } else if self.hdr_preview
                        && status.display.as_ref().is_some_and(|d| d.hdr_active)
                        && status.gamma.as_deref() == Some("pq")
                    {
                        ("HDR", "Windows HDR preview")
                    } else if self.hdr_preview {
                        ("SDR", "SDR tone-mapped preview")
                    } else {
                        ("SDR", "SDR reference preview")
                    };
                    let source_id = if self.library_preview {
                        self.library_selected
                    } else {
                        preview_at(self.timeline(), self.editor.metadata(), self.playhead)
                            .map(|(_, id, _)| id)
                    };
                    let hdr_source = self
                        .editor
                        .metadata()
                        .sources
                        .iter()
                        .find(|source| Some(source.id) == source_id)
                        .is_some_and(|source| {
                            source
                                .interpreted(
                                    self.editor
                                        .metadata()
                                        .interpretations
                                        .get(&source.id)
                                        .copied()
                                        .unwrap_or_default(),
                                )
                                .hdr()
                        });
                    let show_hdr_badge = hdr_source || mode == "HDR";
                    if show_hdr_badge {
                        ui.horizontal(|ui| {
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                egui::Frame::new()
                                    .fill(theme::SURFACE_SUBTLE)
                                    .stroke(Stroke::new(
                                        1.0,
                                        if mode == "HDR" {
                                            theme::SUGGEST
                                        } else {
                                            theme::BORDER
                                        },
                                    ))
                                    .corner_radius(10)
                                    .inner_margin(egui::Margin::symmetric(8, 2))
                                    .show(ui, |ui| {
                                        ui.label(egui::RichText::new(mode).small().color(
                                            if mode == "HDR" {
                                                theme::SUGGEST
                                            } else {
                                                theme::SECONDARY
                                            },
                                        ))
                                        .on_hover_text(detail);
                                    });
                            });
                        });
                    }
                    let available = Vec2::new(
                        ui.available_width(),
                        (stage_h - if show_hdr_badge { 44.0 } else { 14.0 }).max(1.0),
                    );
                    let (viewport, _) = ui.allocate_exact_size(available, Sense::hover());
                    let output = self.preview_output();
                    let aspect = output.width as f32 / output.height as f32;
                    let width = available.x.min(available.y * aspect);
                    let rect = Rect::from_center_size(
                        viewport.center(),
                        Vec2::new(width, width / aspect),
                    );
                    self.controls.insert("preview", rect);
                    self.controls.insert("preview-viewport", viewport);
                    ui.painter().rect_filled(rect, 5.0, Color32::BLACK);
                    let status = self
                        .playback
                        .as_ref()
                        .map(|p| p.status())
                        .unwrap_or_default();
                    let mapped = if self.library_preview {
                        self.library_selected.map(|source| (ClipId(0), source, 0.0))
                    } else {
                        preview_at(self.timeline(), self.editor.metadata(), self.playhead)
                    };
                    let has_source = mapped.is_some();
                    let hdr_preview = self.hdr_preview
                        && self.editor.metadata().output.profile == ColorProfile::Hdr10
                        && !status.software
                        && status.display.as_ref().is_some_and(|d| d.hdr_active);
                    let preview_output = self.effective_preview_output(
                        mapped,
                        rect,
                        ctx.pixels_per_point(),
                        self.software_preview || status.software,
                        hdr_preview,
                    );
                    let expected_key = self.preview_key(mapped, &preview_output, hdr_preview);
                    let expected_content_key =
                        self.preview_content_key(mapped, &self.preview_output(), hdr_preview);
                    let visible = has_source
                        && (status.presentation_key.as_ref() == Some(&expected_key)
                            || status.content_key.as_ref() == Some(&expected_content_key))
                        && status.error.is_none()
                        && self.startup_recovery.is_none();
                    let visible = visible
                        && self.relink.is_none()
                        && !self.quick_clip.open
                        && !self.batch_export.open;
                    let scale = ctx.pixels_per_point();
                    self.video.layout(
                        (rect.left() * scale).round() as i32,
                        (rect.top() * scale).round() as i32,
                        (rect.width() * scale).round() as i32,
                        (rect.height() * scale).round() as i32,
                        visible
                            && !status.software
                            && thumbnails::drag_bounds(ctx)
                                .is_none_or(|drag| !drag.intersects(rect)),
                    );
                    if visible && status.software {
                        if let Some(frame) = status.frame {
                            if self
                                .preview_frame
                                .as_ref()
                                .is_none_or(|previous| !Arc::ptr_eq(previous, &frame))
                            {
                                let mut rgb = Vec::with_capacity(frame.width * frame.height * 3);
                                for row in frame.pixels.chunks(frame.stride).take(frame.height) {
                                    for pixel in row[..frame.width * 4].chunks_exact(4) {
                                        rgb.extend_from_slice(&[pixel[2], pixel[1], pixel[0]]);
                                    }
                                }
                                let image =
                                    egui::ColorImage::from_rgb([frame.width, frame.height], &rgb);
                                if let Some(texture) = &mut self.preview_texture {
                                    texture.set(image, egui::TextureOptions::LINEAR);
                                } else {
                                    self.preview_texture = Some(ctx.load_texture(
                                        "software-preview",
                                        image,
                                        egui::TextureOptions::LINEAR,
                                    ));
                                }
                                self.preview_frame = Some(frame);
                            }
                            if let Some(texture) = &self.preview_texture {
                                ui.painter().image(
                                    texture.id(),
                                    rect,
                                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                    Color32::WHITE,
                                );
                            }
                        }
                    } else if !visible && has_source && status.error.is_none() && !ctx.is_popup_open()
                    {
                        ui.painter().text(
                            rect.center(),
                            Align2::CENTER_CENTER,
                            "Preparing preview…",
                            FontId::proportional(16.0),
                            theme::SECONDARY,
                        );
                    }
                });
                theme::paint_top_specular(ui.painter(), stage.response.rect, 11.0);

                ui.add_space(7.0);

                // Floating Transport Dock Card
                let dock = theme::studio_card_frame(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 5.0;
                    let duration = self.preview_duration();
                    let mut position = self.playhead;
                    let slider_width = ui.spacing().slider_width;
                    ui.spacing_mut().slider_width = ui.available_width() - 8.0;
                    let scrubber = preview_scrubber(ui, &mut position, duration);
                    ui.spacing_mut().slider_width = slider_width;
                    self.controls.insert("scrubber", scrubber.rect);
                    if !self.ignore_scrub_until_release
                        && (scrubber.drag_started()
                            || scrubber.is_pointer_button_down_on()
                            || scrubber.changed())
                    {
                        self.begin_scrub(1);
                        if position != self.playhead {
                            self.seek(position);
                        }
                    }
                    if self.scrub.as_ref().is_some_and(|s| s.owner == 1)
                        && !ui.input(|i| i.pointer.primary_down())
                    {
                        self.end_scrub(None);
                    }
                    let wide = ui.available_width() >= 480.0;
                    if wide {
                        ui.columns(3, |columns| {
                            columns[0].with_layout(
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    self.transport_time(ui, duration);
                                },
                            );
                            columns[1].with_layout(
                                egui::Layout::left_to_right(egui::Align::Center)
                                    .with_main_align(egui::Align::Center),
                                |ui| {
                                    self.transport_buttons(ui);
                                },
                            );
                            columns[2].with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    Self::preview_volume(ui, &mut self.volume);
                                },
                            );
                        });
                    } else {
                        ui.horizontal(|ui| {
                            self.transport_buttons(ui);
                            self.transport_time(ui, duration);
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            Self::preview_volume(ui, &mut self.volume);
                        });
                    }
                });
                theme::paint_top_specular(ui.painter(), dock.response.rect, 11.0);
            });
    }
    fn transport_time(&mut self, ui: &mut egui::Ui, duration: f64) {
        let ms = (self.playhead.max(0.0) * 1000.0).round() as u64;
        let main = format!("{:02}:{:02}", ms / 60000, ms / 1000 % 60);
        let frac = format!(".{:03}", ms % 1000);
        let total = format!(" / {}", time(duration));
        let mut job = egui::text::LayoutJob::default();
        job.append(
            &main,
            0.0,
            egui::TextFormat {
                font_id: FontId::monospace(13.0),
                color: theme::TEXT,
                ..Default::default()
            },
        );
        job.append(
            &frac,
            0.0,
            egui::TextFormat {
                font_id: FontId::monospace(12.0),
                color: theme::MUTED,
                ..Default::default()
            },
        );
        job.append(
            &total,
            0.0,
            egui::TextFormat {
                font_id: FontId::monospace(12.0),
                color: theme::MUTED,
                ..Default::default()
            },
        );
        let response = ui.label(job);
        self.controls.insert("position-label", response.rect);
    }
    fn transport_buttons(&mut self, ui: &mut egui::Ui) {
        let back =
            theme::transport_button(ui, theme::TransportIcon::Previous, "Previous frame (←)");
        self.controls.insert("frame-back", back.rect);
        if back.clicked() {
            self.step_frame(-1);
        }
        let play = theme::transport_button(
            ui,
            if self.play_intent() {
                theme::TransportIcon::Pause
            } else {
                theme::TransportIcon::Play
            },
            if self.play_intent() {
                "Pause (Space)"
            } else {
                "Play (Space)"
            },
        );
        self.controls.insert("transport-play", play.rect);
        if play.clicked() {
            self.toggle_playback();
        }
        let next = theme::transport_button(ui, theme::TransportIcon::Next, "Next frame (→)");
        self.controls.insert("frame-forward", next.rect);
        if next.clicked() {
            self.step_frame(1);
        }
    }
    fn preview_volume(ui: &mut egui::Ui, volume: &mut f64) {
        theme::slim_slider(ui, volume, 0.0, 100.0, false, 84.0, "Volume");
        let vol_icon = if *volume <= 0.5 {
            icons::Icon::VolumeMuted
        } else if *volume < 50.0 {
            icons::Icon::VolumeLow
        } else {
            icons::Icon::VolumeHigh
        };
        if theme::icon_button(
            ui,
            vol_icon,
            if *volume <= 0.5 {
                "Unmute preview"
            } else {
                "Mute preview"
            },
            theme::ButtonTone::Ghost,
            24.0,
        )
        .clicked()
        {
            *volume = if *volume <= 0.5 { 70.0 } else { 0.0 };
        }
    }
    /// Timeline time for a player position, when the status belongs to a
    /// crossfade preview request.
    fn transition_time(&self, status: &crate::playback::Status, position: f64) -> Option<f64> {
        let (generation, start, duration) = self.transition_request?;
        (status.generation == generation).then(|| start + position.clamp(0.0, duration))
    }
    pub(super) fn playback(&mut self, ctx: &egui::Context) {
        self.transitions
            .update(self.tools.as_ref(), &self.editor, ctx);
        if let Some(error) = self.transitions.last_error.take() {
            self.set_transient_message(
                format!("Crossfade preview unavailable, export is not affected: {error}"),
                6.0,
            );
        }
        if let Some(warning) = self
            .audio_playback
            .as_ref()
            .and_then(|p| p.status().warning)
        {
            self.set_message(warning);
        }
        if let Some(error) = self.audio_playback.as_ref().and_then(|p| p.status().error) {
            self.playing = false;
            self.set_message(error);
        }
        let elapsed = self.last_tick.elapsed().as_secs_f64().min(0.25);
        self.last_tick = Instant::now();
        let status = self
            .playback
            .as_ref()
            .map(|p| p.status())
            .unwrap_or_default();
        if let Some(error) = &status.error {
            self.stepping = None;
            self.playing = false;
            self.set_message(error.clone());
        }
        if self
            .stepping
            .as_ref()
            .is_some_and(|s| s.generation == Some(status.generation) && status.ready)
        {
            let stepping = self.stepping.take().unwrap();
            if let Some(time) = self.transition_time(&status, status.seek_position) {
                // Inside a crossfade preview, frame steps move along the timeline.
                self.playhead = time.clamp(0.0, self.preview_duration());
            } else if let Some((id, before)) = stepping.trim {
                if let Some(clip) = self
                    .editor
                    .timeline()
                    .clips()
                    .iter()
                    .find(|c| c.id == id)
                    .cloned()
                {
                    let current = status.seek_position.clamp(
                        clip.source_in,
                        (clip.source_out - 0.000001).max(clip.source_in),
                    );
                    self.selected = Some(id);
                    self.playhead = clip.timeline_start + current - clip.source_in;
                    let end = if status.ended {
                        clip.source_out
                    } else {
                        status.position.min(clip.source_out)
                    };
                    if before {
                        self.trim(Some(current), None);
                    } else if end > current + 0.000001 && end < clip.source_out - 0.000001 {
                        self.trim(None, Some(end));
                    } else {
                        self.seek(self.playhead);
                    }
                }
            } else {
                let outside_retained = !self.library_preview
                    && preview_at(self.timeline(), self.editor.metadata(), self.playhead)
                        .and_then(|(id, _, _)| self.timeline().clips().iter().find(|c| c.id == id))
                        .is_some_and(|c| {
                            status.position < c.source_in || status.position >= c.source_out
                        });
                let position = if self.library_preview {
                    status.position
                } else {
                    preview_at(self.timeline(), self.editor.metadata(), self.playhead)
                        .and_then(|(id, _, _)| self.timeline().clips().iter().find(|c| c.id == id))
                        .map_or(self.playhead, |clip| {
                            if status.ended {
                                clip.timeline_end()
                            } else {
                                clip.timeline_start
                                    + (status.position - clip.source_in).clamp(0.0, clip.duration())
                            }
                        })
                };
                if outside_retained
                    || !self.library_preview
                        && preview_at(self.timeline(), self.editor.metadata(), position)
                            .map(|(id, _, _)| id)
                            != preview_at(self.timeline(), self.editor.metadata(), self.playhead)
                                .map(|(id, _, _)| id)
                {
                    self.seek(position);
                } else {
                    self.playhead = position.clamp(0.0, self.preview_duration());
                }
            }
        }
        if self
            .settling
            .as_ref()
            .is_some_and(|s| s.generation == Some(status.generation) && status.ready)
        {
            let settling = self.settling.take().unwrap();
            if let Some(id) = settling.last_frame
                && let Some(clip) = self.timeline().clips().iter().find(|c| c.id == id)
                && self.playhead >= clip.timeline_start
                && self.playhead < clip.timeline_end()
            {
                self.playhead = clip.timeline_start
                    + (status.position - clip.source_in).clamp(0.0, clip.duration() - 0.000001);
            }
            self.playing = settling.resume && self.playhead < self.preview_duration();
        }
        if self
            .settling
            .as_ref()
            .is_some_and(|s| s.started.elapsed() > Duration::from_secs(20))
        {
            self.settling = None;
            self.playing = false;
            self.set_message("Preview seek timed out · scrub again to retry");
        }
        let gap = !self.library_preview && self.timeline().source_at(self.playhead).is_none();
        if self.playing && (gap || status.ready && status.generation == self.generation) {
            if gap {
                self.playhead += elapsed;
            } else if self.library_preview {
                self.playhead = if status.ended {
                    self.preview_duration()
                } else {
                    status.position
                };
            } else if let Some(time) = self.transition_time(&status, status.position) {
                let (_, start, duration) = self.transition_request.unwrap_or_default();
                self.playhead = if status.ended { start + duration } else { time };
            } else if let Some((id, _, _)) = self.timeline().source_at(self.playhead)
                && let Some(clip) = self.timeline().clips().iter().find(|c| c.id == id)
            {
                self.playhead = if status.ended {
                    clip.timeline_end()
                } else {
                    clip.timeline_start
                        + (status.position - clip.source_in).clamp(0.0, clip.duration())
                };
            }
            if let Some(preview_end) = self.highlight.preview_end
                && self.playhead >= preview_end
            {
                self.playhead = preview_end;
                self.playing = false;
                self.highlight.preview_end = None;
            }
            if self.playhead >= self.preview_duration() {
                self.playhead = self.preview_duration();
                self.playing = false;
                self.highlight.preview_end = None;
            }
        }
        let mapped = if self.library_preview {
            self.library_selected
                .and_then(|id| self.editor.metadata().sources.iter().find(|s| s.id == id))
                .map(|s| {
                    (
                        ClipId(0),
                        s.id,
                        self.playhead
                            .min((s.duration - s.rate.frame_seconds()).max(0.0)),
                    )
                })
        } else {
            preview_at(self.timeline(), self.editor.metadata(), self.playhead)
        };
        // A rendered crossfade replaces both sections over its span.
        let crossfade = (!self.library_preview && self.preview_timeline.is_none())
            .then(|| self.transitions.ready_at(self.playhead))
            .flatten();
        if crossfade.is_none()
            && !self.library_preview
            && self.transitions.pending_at(self.playhead)
        {
            if !self.transition_notice {
                self.transition_notice = true;
                self.set_transient_message(TRANSITION_NOTICE, 2.5);
            }
        } else if std::mem::take(&mut self.transition_notice) && self.message == TRANSITION_NOTICE {
            // The notice is stale once the render is ready or the playhead leaves it.
            self.clear_message();
        }
        let source = mapped
            .and_then(|(_, id, _)| self.editor.metadata().sources.iter().find(|s| s.id == id))
            .map(|s| {
                s.interpreted(
                    self.editor
                        .metadata()
                        .interpretations
                        .get(&s.id)
                        .copied()
                        .unwrap_or_default(),
                )
            });
        if self.playing
            && !self.library_preview
            && let Some((id, source, _)) = mapped
        {
            if self.selected_audio.is_none() {
                self.selected = Some(id);
            }
            self.library_selected = Some(source);
        }
        let mut adjustment = mapped
            .and_then(|(id, _, _)| self.editor.metadata().adjustments.get(&id))
            .cloned()
            .unwrap_or_default();
        if !self.library_preview
            && let Some((id, _, _)) = mapped
        {
            // Export replaces fades with the crossfade on that side; preview matches.
            let clips = self.timeline().clips();
            let adjustments = &self.editor.metadata().adjustments;
            if let Some(index) = clips.iter().position(|c| c.id == id) {
                if project_store::active_crossfade(clips, adjustments, index) > 0.0 {
                    adjustment.video_fade_in = 0.0;
                    adjustment.fade_in = 0.0;
                }
                if project_store::active_crossfade(clips, adjustments, index + 1) > 0.0 {
                    adjustment.video_fade_out = 0.0;
                    adjustment.fade_out = 0.0;
                }
            }
        }
        let hdr_preview = self.hdr_preview
            && self.editor.metadata().output.profile == ColorProfile::Hdr10
            && !status.software
            && status.display.as_ref().is_some_and(|d| d.hdr_active);
        let rect = self
            .controls
            .get("preview")
            .copied()
            .unwrap_or(Rect::NOTHING);
        let output = self.effective_preview_output(
            if crossfade.is_some() { None } else { mapped },
            rect,
            ctx.pixels_per_point(),
            self.software_preview || status.software,
            hdr_preview,
        );
        let (source, adjustment, content_key, key) = if let Some(crossfade) = &crossfade {
            let content_key = format!("crossfade|{}|{hdr_preview}", crossfade.key);
            let key = format!("{content_key}|{output:?}");
            (
                Some(crossfade.source.clone()),
                ClipSettings::default(),
                content_key,
                key,
            )
        } else {
            (
                source,
                adjustment,
                self.preview_content_key(mapped, &self.preview_output(), hdr_preview),
                self.preview_key(mapped, &output, hdr_preview),
            )
        };
        if self.request_key != key {
            if self
                .stepping
                .as_ref()
                .is_some_and(|s| s.generation.is_some())
            {
                self.stepping = None;
            }
            self.generation += 1;
            self.request_key = key;
        }
        if let Some(crossfade) = &crossfade {
            self.transition_request = Some((self.generation, crossfade.start, crossfade.duration));
        }
        if let Some(settling) = &mut self.settling {
            settling.generation.get_or_insert(self.generation);
        }
        if let Some(stepping) = &mut self.stepping {
            stepping.generation.get_or_insert(self.generation);
        }
        if source.is_some()
            && (self.playback.is_none()
                || status.error.is_some() && status.generation != self.generation)
            && let Some(tools) = self.tools.clone()
        {
            drop(self.playback.take());
            drop(self.audio_playback.take());
            self.playback = Some(Playback::new(
                tools,
                self.video.handle(),
                self.software_preview,
                ctx.clone(),
            ));
        }
        if let Some(playback) = &self.playback
            && let Some(crossfade) = &crossfade
        {
            playback.submit(Request {
                generation: self.generation,
                presentation_key: self.request_key.clone(),
                content_key,
                source,
                adjustment,
                output,
                position: (self.playhead - crossfade.start).clamp(0.0, crossfade.duration),
                start: 0.0,
                end: crossfade.duration,
                playing: self.playing,
                scrubbing: self.scrub.is_some() || self.drag.as_ref().is_some_and(|d| d.mode != 0),
                volume: self.volume,
                hdr_preview,
                steps: self.stepping.as_ref().map_or(0, |s| s.count),
                last_frame: false,
            });
        } else if let Some(playback) = &self.playback {
            let end = mapped
                .and_then(|(id, _, _)| {
                    self.timeline()
                        .clips()
                        .iter()
                        .find(|c| c.id == id)
                        .map(|c| c.source_out)
                })
                .or_else(|| source.as_ref().map(|s| s.duration))
                .unwrap_or(0.0);
            playback.submit(Request {
                generation: self.generation,
                presentation_key: self.request_key.clone(),
                content_key,
                source,
                adjustment,
                output,
                position: mapped.map_or(0.0, |(_, _, time)| time),
                start: mapped
                    .and_then(|(id, _, _)| {
                        self.timeline()
                            .clips()
                            .iter()
                            .find(|c| c.id == id)
                            .map(|c| c.source_in)
                    })
                    .unwrap_or(0.0),
                end,
                playing: self.playing,
                scrubbing: self.scrub.is_some() || self.drag.as_ref().is_some_and(|d| d.mode != 0),
                volume: self.volume,
                hdr_preview,
                steps: self.stepping.as_ref().map_or(0, |s| s.count),
                last_frame: self
                    .settling
                    .as_ref()
                    .and_then(|s| s.last_frame)
                    .is_some_and(|id| mapped.is_some_and(|(clip, _, _)| clip == id)),
            });
        }
        self.update_audio_playback(ctx);
    }
}

pub(super) fn preview_scrubber(
    ui: &mut egui::Ui,
    position: &mut f64,
    duration: f64,
) -> egui::Response {
    let width = ui.available_width().max(64.0);
    theme::slim_slider(
        ui,
        position,
        0.0,
        duration.max(0.001),
        false,
        width,
        "Preview position",
    )
}
