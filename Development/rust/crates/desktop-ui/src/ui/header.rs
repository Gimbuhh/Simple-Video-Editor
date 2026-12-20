use super::*;

impl EditorApp {
    pub(super) fn top(&mut self, ctx: &egui::Context) {
        for key in [
            "file-new",
            "file-open",
            "file-save-as",
            "software-preview",
            "clear-cache",
            "open-with",
            "check-updates",
            "github",
            "update-notice",
            "update-open",
            "update-skip",
            "export-settings",
        ] {
            self.controls.remove(key);
        }
        egui::TopBottomPanel::top("header")
            .frame(theme::top_bar_frame())
            .show(ctx, |ui| {
                let mut left_edge = ui.min_rect().left();
                let mut right_edge = ui.max_rect().right();
                let row = ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if theme::icon_button(
                        ui,
                        icons::Icon::Sidebar,
                        if self.left_collapsed {
                            "Show clips sidebar"
                        } else {
                            "Hide clips sidebar"
                        },
                        theme::ButtonTone::Ghost,
                        28.0,
                    )
                    .clicked()
                    {
                        self.left_collapsed = !self.left_collapsed;
                    }
                    let file = theme::ghost_menu_button(ui, "File", None, |ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        let new = ui
                            .add_enabled_ui(!self.busy, |ui| theme::menu_item(ui, "New project"))
                            .inner;
                        self.controls.insert("file-new", new.rect);
                        if new.clicked() {
                            self.new_project();
                            ui.close();
                        }
                        if ui
                            .add_enabled_ui(!self.busy && !self.exporting, |ui| {
                                theme::menu_item(ui, "New tab")
                            })
                            .inner
                            .clicked()
                        {
                            self.new_tab();
                            ui.close();
                        }
                        let open = ui
                            .add_enabled_ui(!self.busy && self.tools.is_some(), |ui| {
                                theme::menu_item(ui, "Open project…")
                            })
                            .inner;
                        self.controls.insert("file-open", open.rect);
                        if open.clicked() {
                            ui.close();
                            if let Ok(paths) =
                                platform_windows::choose_files(self.owner, false, true)
                                && let Some(path) = paths.into_iter().next()
                            {
                                self.open(path);
                            }
                        }
                        ui.separator();
                        let save = ui
                            .add_enabled_ui(
                                !self.busy
                                    && (!self.editor.timeline().clips().is_empty()
                                        || !self.editor.metadata().audio_items.is_empty()),
                                |ui| theme::menu_item(ui, "Save as…"),
                            )
                            .inner;
                        self.controls.insert("file-save-as", save.rect);
                        if save.clicked() {
                            self.save(true);
                            ui.close();
                        }
                    })
                    .response
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                    file.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), "File")
                    });
                    self.controls.insert("file-menu", file.rect);
                    left_edge = file.rect.right() + 12.0;

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let has_content = !self.editor.timeline().clips().is_empty()
                            || !self.editor.metadata().audio_items.is_empty();
                        let export = ui
                            .add_enabled_ui(!self.busy && has_content, |ui| {
                                theme::studio_button(
                                    ui,
                                    theme::ButtonTone::Primary,
                                    None,
                                    Some(icons::Icon::Export),
                                    "Export",
                                    Vec2::new(102.0, 34.0),
                                    34.0,
                                )
                            })
                            .inner;
                        self.controls.insert("export", export.rect);
                        if export.clicked() {
                            self.export();
                        }
                        if self.editor.timeline().clips().len() >= 2 {
                            let batch_btn = ui
                                .add_enabled_ui(!self.busy, |ui| {
                                    theme::studio_button(
                                        ui,
                                        theme::ButtonTone::Soft,
                                        None,
                                        None,
                                        "Export clips…",
                                        Vec2::new(102.0, 28.0),
                                        28.0,
                                    )
                                })
                                .inner
                                .on_hover_text(
                                    "Export each timeline clip as its own separate MP4 file",
                                );
                            self.controls.insert("export-clips", batch_btn.rect);
                            if batch_btn.clicked() {
                                self.open_batch_export();
                            }
                        } else {
                            self.controls.remove("export-clips");
                        }
                        self.more_options(ui);
                        let save_btn = ui
                            .add_enabled_ui(!self.busy && has_content, |ui| {
                                theme::studio_button(
                                    ui,
                                    theme::ButtonTone::Ghost,
                                    Some(icons::Icon::Save),
                                    None,
                                    "Save",
                                    Vec2::new(68.0, 28.0),
                                    28.0,
                                )
                            })
                            .inner;
                        if save_btn.clicked() {
                            self.save(false);
                        }
                        right_edge = save_btn.rect.left() - 12.0;
                        if let Some(notice) = self.update_notice(ui) {
                            right_edge = notice.left() - 12.0;
                        }
                    });
                });

                // True window-centered project title (click to rename inline!) + subtle badge.
                let bar_rect = row.response.rect;
                if right_edge > left_edge + 48.0 {
                    let cy = bar_rect.center().y;
                    let max_w = (right_edge - left_edge).max(1.0);
                    if let Some(mut draft) = self.editing_title.take() {
                        let edit_w = max_w.clamp(96.0, 220.0);
                        let edit_rect = Rect::from_center_size(
                            Pos2::new(
                                bar_rect
                                    .center()
                                    .x
                                    .clamp(left_edge + edit_w * 0.5, right_edge - edit_w * 0.5),
                                cy,
                            ),
                            Vec2::new(edit_w, 26.0),
                        );
                        let mut commit = false;
                        let mut cancel = false;
                        ui.painter().rect(
                            edit_rect,
                            7.0,
                            theme::RAIL,
                            Stroke::new(1.25, theme::ACCENT),
                            egui::StrokeKind::Inside,
                        );
                        ui.scope_builder(
                            egui::UiBuilder::new().max_rect(edit_rect.shrink2(Vec2::new(8.0, 2.0))),
                            |ui| {
                                let edit = ui.add_sized(
                                    Vec2::new(edit_rect.width() - 16.0, 22.0),
                                    egui::TextEdit::singleline(&mut draft)
                                        .id(egui::Id::new("project-title-edit"))
                                        .frame(false)
                                        .horizontal_align(egui::Align::Center)
                                        .hint_text("Project name"),
                                );
                                if self.title_focus_pending {
                                    edit.request_focus();
                                    self.title_focus_pending = false;
                                }
                                if ui.input_mut(|i| {
                                    i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)
                                }) {
                                    cancel = true;
                                } else if ui.input_mut(|i| {
                                    i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)
                                }) || edit.lost_focus()
                                {
                                    commit = true;
                                }
                            },
                        );
                        if commit {
                            self.commit_project_title(draft);
                        } else if !cancel {
                            self.editing_title = Some(draft);
                        }
                    } else {
                        let project_name = self.project_display_name();
                        let dirty = self.dirty();
                        let badge = self.editor.metadata().sources.first().map(|s| {
                            let fps = s.rate.fps().round() as u32;
                            if s.hdr() {
                                format!("{}p{} HDR", s.height, fps)
                            } else {
                                format!("{}p{}", s.height, fps)
                            }
                        });
                        let title_font =
                            FontId::new(13.5, egui::FontFamily::Name("ui-semibold".into()));
                        let title_cap_cy = theme::cap_center_y(ui, title_font.clone());
                        let title_galley = ui.fonts_mut(|f| {
                            f.layout_no_wrap(
                                project_name.clone(),
                                title_font,
                                if dirty { theme::TEXT } else { theme::SECONDARY },
                            )
                        });
                        let badge_font = FontId::proportional(11.0);
                        let badge_cap_cy = theme::cap_center_y(ui, badge_font.clone());
                        let badge_galley = badge.as_ref().map(|b| {
                            ui.fonts_mut(|f| {
                                f.layout_no_wrap(b.clone(), badge_font, theme::SECONDARY)
                            })
                        });
                        let dot_w = if dirty { 12.0 } else { 0.0 };
                        let badge_w = badge_galley
                            .as_ref()
                            .map_or(0.0, |g| g.size().x + 14.0 + 8.0);
                        let show_badge = title_galley.size().x + dot_w + badge_w <= max_w;
                        let total_w = (title_galley.size().x
                            + dot_w
                            + if show_badge { badge_w } else { 0.0 })
                        .min(max_w);
                        let center_x = bar_rect
                            .center()
                            .x
                            .clamp(left_edge + total_w * 0.5, right_edge - total_w * 0.5);
                        let start_x = center_x - total_w * 0.5;
                        let ppp = ui.pixels_per_point();
                        let tw = title_galley.size().x;
                        let title_hit = Rect::from_min_max(
                            Pos2::new((start_x - 8.0).max(left_edge), cy - 13.0),
                            Pos2::new((start_x + tw + dot_w + 8.0).min(right_edge), cy + 13.0),
                        );
                        let title_resp = ui
                            .interact(
                                title_hit,
                                egui::Id::new("project-title-btn"),
                                Sense::click(),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text("Click to rename project");
                        let hover_t = ui.ctx().animate_bool_with_time(
                            egui::Id::new("project-title-h"),
                            title_resp.hovered() && !self.busy,
                            0.12,
                        );
                        let clip = Rect::from_min_max(
                            Pos2::new(left_edge, bar_rect.top()),
                            Pos2::new(right_edge, bar_rect.bottom()),
                        );
                        let painter = ui.painter().with_clip_rect(clip);
                        if hover_t > 0.01 {
                            painter.rect(
                                title_hit,
                                6.5,
                                theme::HOVER.gamma_multiply(hover_t * 0.75),
                                Stroke::new(
                                    1.0,
                                    theme::BORDER_STRONG.gamma_multiply(hover_t * 0.6),
                                ),
                                egui::StrokeKind::Inside,
                            );
                        }
                        let fg = if dirty {
                            theme::TEXT
                        } else {
                            theme::lerp_color(theme::SECONDARY, theme::TEXT, hover_t)
                        };
                        painter.galley(
                            Pos2::new(
                                (start_x * ppp).round() / ppp,
                                ((cy - title_cap_cy) * ppp).round() / ppp,
                            ),
                            title_galley,
                            fg,
                        );
                        let mut x = start_x + tw;
                        if dirty {
                            let dot_c = Pos2::new(x + 7.0, cy);
                            painter.circle_filled(dot_c, 5.0, theme::ACCENT.gamma_multiply(0.24));
                            painter.circle_filled(dot_c, 2.7, theme::ACCENT_SOFT);
                            x += dot_w;
                        }
                        if show_badge && let Some(bg_galley) = badge_galley {
                            let pill_rect = Rect::from_min_size(
                                Pos2::new(x + 10.0, cy - 9.5),
                                Vec2::new(bg_galley.size().x + 14.0, 19.0),
                            );
                            painter.rect(
                                pill_rect,
                                9.5,
                                theme::SURFACE_SUBTLE,
                                Stroke::new(1.0, theme::BORDER),
                                egui::StrokeKind::Inside,
                            );
                            let b_ink = if bg_galley.mesh_bounds.is_positive() {
                                bg_galley.mesh_bounds
                            } else {
                                bg_galley.rect
                            };
                            painter.galley(
                                Pos2::new(
                                    ((pill_rect.center().x - b_ink.center().x) * ppp).round() / ppp,
                                    ((pill_rect.center().y - badge_cap_cy) * ppp).round() / ppp,
                                ),
                                bg_galley,
                                theme::SECONDARY,
                            );
                        }
                        if title_resp.clicked() && !self.busy {
                            self.editing_title = Some(if project_name == "Untitled" {
                                String::new()
                            } else {
                                project_name
                            });
                            self.title_focus_pending = true;
                        }
                    }
                }
                let bottom = ui.max_rect();
                ui.painter().line_segment(
                    [
                        Pos2::new(bottom.left() - 12.0, bottom.bottom() + 6.5),
                        Pos2::new(bottom.right() + 12.0, bottom.bottom() + 6.5),
                    ],
                    Stroke::new(1.0, theme::BORDER),
                );
            });
        if !self.busy
            && !self.exporting
            && let Some(deadline) = self.message_expires_at
        {
            let now = Instant::now();
            if now >= deadline {
                self.clear_message();
            } else {
                repaint_after(ctx, deadline.saturating_duration_since(now));
            }
        }
        let audio_warning = self
            .playback
            .as_ref()
            .and_then(|p| p.status().audio_warning);
        if self.busy || self.exporting || !self.message.is_empty() || audio_warning.is_some() {
            egui::TopBottomPanel::bottom("status")
                .frame(theme::canvas_gutter(egui::Margin {
                    left: 8,
                    right: 8,
                    top: 0,
                    bottom: 6,
                }))
                .show(ctx, |ui| {
                    let card =
                        theme::studio_card_frame(egui::Margin::symmetric(12, 6)).show(ui, |ui| {
                            theme::action_row(ui, |ui| {
                                if self.busy {
                                    ui.spinner();
                                }
                                if !self.message.is_empty() {
                                    ui.label(
                                        egui::RichText::new(&self.message)
                                            .size(12.5)
                                            .color(theme::TEXT),
                                    );
                                }
                                if let Some(warning) = &audio_warning {
                                    ui.label(
                                        egui::RichText::new(warning)
                                            .size(12.5)
                                            .color(theme::SUGGEST_TEXT),
                                    );
                                }
                                if self.busy
                                    && theme::studio_button(
                                        ui,
                                        theme::ButtonTone::Soft,
                                        None,
                                        None,
                                        "Cancel",
                                        Vec2::new(64.0, 24.0),
                                        24.0,
                                    )
                                    .clicked()
                                {
                                    self.cancel.store(true, Ordering::Release);
                                }
                            });
                            if self.exporting {
                                ui.add_space(4.0);
                                ui.add(
                                    egui::ProgressBar::new(self.progress as f32).show_percentage(),
                                );
                            }
                        });
                    theme::paint_top_specular(ui.painter(), card.response.rect, 11.0);
                });
        }
    }
    fn more_options(&mut self, ui: &mut egui::Ui) {
        let menu = theme::ghost_menu_button(ui, "", Some(icons::Icon::More), |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let software = ui
                .add_enabled_ui(!self.busy, |ui| {
                    theme::menu_toggle(ui, &mut self.software_preview, "Software preview")
                })
                .inner
                .on_hover_text(
                    "Use CPU-rendered SDR video if native GPU preview has problems.",
                );
            self.controls.insert("software-preview", software.rect);
            if software.changed() {
                if let Some(tools) = self.tools.clone() {
                    self.stepping = None;
                    if self.playback.take().is_some() {
                        self.playback = Some(Playback::new(
                            tools,
                            self.video.handle(),
                            self.software_preview,
                            ui.ctx().clone(),
                        ));
                    }
                    self.request_key.clear();
                }
                ui.close();
            }
            let cache = ui
                .add_enabled_ui(!self.busy && self.tools.is_some(), |ui| {
                    theme::menu_item(ui, "Clear generated cache")
                })
                .inner
                .on_hover_text("Remove temporary thumbnails and waveforms to free disk space. Recordings and projects stay untouched.");
            self.controls.insert("clear-cache", cache.rect);
            self.open_with_item(ui);
            let mut check = self.updates.enabled;
            let updates = theme::menu_toggle(ui, &mut check, "Check for updates").on_hover_text(
                "Once a day at startup, ask GitHub whether a newer version is out. Nothing is downloaded.",
            );
            self.controls.insert("check-updates", updates.rect);
            if updates.changed() {
                self.updates.enabled = check;
                // Turning checks on asks now if a check is due; verification stays offline.
                self.update_attempted = self.verification.is_some();
                self.save_update_state();
                ui.close();
            }
            let mark = self.github_mark(ui.ctx());
            let github = theme::menu_item_with_mark(ui, "GitHub", mark.as_ref())
                .on_hover_text("Open the project's GitHub page in your browser.");
            self.controls.insert("github", github.rect);
            if github.clicked() {
                if let Err(error) = platform_windows::open_url(crate::updates::REPOSITORY) {
                    self.fail(format!("The GitHub page could not be opened: {error}"));
                }
                ui.close();
            }
            if cache.clicked()
                && let Some(tools) = self.tools.clone()
            {
                self.busy = true;
                let protected = self
                    .editor
                    .metadata()
                    .sources
                    .iter()
                    .map(|s| PathBuf::from(&s.path))
                    .collect::<Vec<_>>();
                let tx = self.tx.clone();
                self.jobs.push(std::thread::spawn(move || {
                    let _ = tx.send(Event::Cache(
                        tools.clear_cache(&protected).map_err(|e| e.to_string()),
                    ));
                }));
                ui.close();
            }
            ui.separator();
            let quick_clip = ui
                .add_enabled_ui(!self.busy, |ui| theme::menu_item(ui, "Stream Deck setup…"))
                .inner
                .on_hover_text("Save a Stream Deck shortcut or copy the background launch command for Shadowplay.");
            if quick_clip.clicked() {
                self.open_quick_clip_setup();
                ui.close();
            }
        }).response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("More options");
        menu.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), "More options")
        });
        self.controls.insert("more-options", menu.rect);
    }

    pub(super) fn check_for_updates(&mut self) {
        if self.update_attempted
            || self.update_path.is_none()
            || !self.updates.due(crate::updates::now())
        {
            return;
        }
        self.update_attempted = true;
        let tx = self.tx.clone();
        // Not joined on close: a slow network must never delay quitting.
        std::thread::spawn(move || {
            let _ = tx.send(Event::Update(crate::updates::check()));
        });
    }

    pub(super) fn save_update_state(&self) {
        if let Some(path) = &self.update_path {
            let _ = self.updates.save(path);
        }
    }

    /// The GitHub mark, resampled once per pixel scale so it stays crisp at menu size.
    fn github_mark(&mut self, ctx: &egui::Context) -> Option<egui::TextureHandle> {
        let width = (14.0 * ctx.pixels_per_point()).round().max(1.0) as u32;
        if self.github_mark.as_ref().is_none_or(|(w, _)| *w != width) {
            let image =
                image::load_from_memory(include_bytes!("../../../../../assets/github-mark.png"))
                    .ok()?;
            let height = (width * image.height()).div_ceil(image.width()).max(1);
            let image = image
                .resize_exact(width, height, image::imageops::FilterType::Lanczos3)
                .to_rgba8();
            let size = [image.width() as usize, image.height() as usize];
            let color = egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw());
            let texture = ctx.load_texture("github-mark", color, egui::TextureOptions::LINEAR);
            self.github_mark = Some((width, texture));
        }
        self.github_mark
            .as_ref()
            .map(|(_, texture)| texture.clone())
    }

    /// A quiet header notice for a newer release: open its page or skip it.
    fn update_notice(&mut self, ui: &mut egui::Ui) -> Option<Rect> {
        let current = env!("CARGO_PKG_VERSION");
        let release = self.updates.notice(current)?.clone();
        let menu = theme::ghost_menu_button(ui, "Update available", None, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            // Indented like the menu rows below, so every line starts at one edge.
            ui.horizontal(|ui| {
                ui.add_space(theme::MENU_TEXT_INSET);
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(format!(
                            "Simple Video Editor v{} is available. You have v{current}.",
                            release.version
                        ))
                        .color(theme::SECONDARY),
                    )
                    .wrap_mode(egui::TextWrapMode::Extend),
                );
                ui.add_space(theme::MENU_TEXT_INSET);
            });
            ui.add_space(2.0);
            let open = theme::menu_item(ui, "Open download page")
                .on_hover_text("Open the release page on GitHub in your browser.");
            self.controls.insert("update-open", open.rect);
            if open.clicked() {
                if let Err(error) = platform_windows::open_url(&release.url) {
                    self.fail(format!("The download page could not be opened: {error}"));
                }
                ui.close();
            }
            let skip = theme::menu_item(ui, "Skip this version")
                .on_hover_text("Hide this notice until a newer version is out.");
            self.controls.insert("update-skip", skip.rect);
            if skip.clicked() {
                self.updates.skipped = Some(release.version.clone());
                self.save_update_state();
                ui.close();
            }
        });
        let rect = menu.response.rect;
        ui.painter()
            .circle_filled(rect.right_top() + Vec2::new(-5.0, 6.0), 3.0, theme::SUGGEST);
        menu.response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Update available")
        });
        self.controls.insert("update-notice", rect);
        Some(rect)
    }

    /// Adds or removes this copy in the Windows "Open with" menu. Setup manages installed copies.
    fn open_with_item(&mut self, ui: &mut egui::Ui) {
        use platform_windows::OpenWithState;
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        let state = self.open_with.state(&exe);
        let (label, hint) = match &state {
            OpenWithState::Installed => return,
            OpenWithState::Off => (
                "Add to \"Open with\"",
                "List this editor under \"Open with\" for MP4, MKV, MOV, WebM, AVI and M4V videos, and open .sveproject files with it. Default apps stay unchanged.".to_owned(),
            ),
            OpenWithState::ThisCopy => (
                "Remove from \"Open with\"",
                "Remove this editor from \"Open with\". Your files and default apps stay unchanged.".to_owned(),
            ),
            OpenWithState::OtherCopy(path) => (
                "Use this copy for \"Open with\"",
                format!("\"Open with\" currently starts {}.", path.display()),
            ),
        };
        let item = ui
            .add_enabled_ui(!self.busy, |ui| theme::menu_item(ui, label))
            .inner
            .on_hover_text(hint);
        self.controls.insert("open-with", item.rect);
        if item.clicked() {
            let removing = state == OpenWithState::ThisCopy;
            let result = if removing {
                self.open_with.unregister()
            } else {
                self.open_with.register(&exe)
            };
            match result {
                Ok(()) if removing => self.set_transient_message("Removed from \"Open with\"", 3.5),
                Ok(()) => self.set_transient_message(
                    "Added to \"Open with\" for videos and .sveproject files",
                    3.5,
                ),
                Err(error) => self.fail(format!("\"Open with\" could not be updated: {error}")),
            }
            ui.close();
        }
    }
}
