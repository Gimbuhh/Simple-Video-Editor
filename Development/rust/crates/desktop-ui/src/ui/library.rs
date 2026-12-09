use super::*;

impl EditorApp {
    pub(super) fn library(&mut self, ctx: &egui::Context) {
        for key in [
            "recording-search",
            "add-selected",
            "add-all",
            "first-recording",
        ] {
            self.controls.remove(key);
        }
        if self.left_collapsed {
            egui::SidePanel::left("recordings-collapsed")
                .frame(theme::canvas_gutter(egui::Margin {
                    left: 8,
                    right: 0,
                    top: 8,
                    bottom: 8,
                }))
                .resizable(false)
                .exact_width(54.0)
                .show(ctx, |ui| {
                    let card =
                        theme::studio_card_frame(egui::Margin::symmetric(6, 10)).show(ui, |ui| {
                            ui.set_min_height(ui.available_height());
                            ui.vertical_centered(|ui| {
                                ui.spacing_mut().item_spacing.y = 8.0;
                                let count = self.editor.metadata().sources.len();
                                let expand = theme::icon_button(
                                    ui,
                                    icons::Icon::Film,
                                    "Show clips sidebar",
                                    theme::ButtonTone::Soft,
                                    32.0,
                                );
                                if count > 0 {
                                    let badge = Pos2::new(
                                        expand.rect.right() - 2.0,
                                        expand.rect.top() + 3.0,
                                    );
                                    ui.painter().circle_filled(badge, 7.0, theme::ACCENT);
                                    ui.painter().text(
                                        badge,
                                        Align2::CENTER_CENTER,
                                        count.to_string(),
                                        FontId::proportional(9.5),
                                        Color32::WHITE,
                                    );
                                }
                                if expand.clicked() {
                                    self.left_collapsed = false;
                                }
                                if ui
                                    .add_enabled_ui(!self.busy && self.tools.is_some(), |ui| {
                                        theme::icon_button(
                                            ui,
                                            icons::Icon::Plus,
                                            "Import recordings",
                                            theme::ButtonTone::Ghost,
                                            32.0,
                                        )
                                    })
                                    .inner
                                    .clicked()
                                    && let Ok(paths) =
                                        platform_windows::choose_files(self.owner, false, false)
                                {
                                    self.import(paths);
                                }
                            });
                        });
                    theme::paint_top_specular(ui.painter(), card.response.rect, 11.0);
                });
            return;
        }
        egui::SidePanel::left("recordings-graphite")
            .frame(theme::canvas_gutter(egui::Margin {
                left: 8,
                right: 0,
                top: 8,
                bottom: 8,
            }))
            .resizable(true)
            .default_width(254.0)
            .width_range(228.0..=340.0)
            .show(ctx, |ui| {
                let card = theme::studio_card_frame(egui::Margin::same(11)).show(ui, |ui| {
                    ui.set_min_height(ui.available_height());
                    if self.busy && !self.exporting {
                        ui.disable();
                    }
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("Clips")
                                .font(FontId::new(
                                    14.5,
                                    egui::FontFamily::Name("ui-semibold".into()),
                                ))
                                .color(theme::TEXT),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add_enabled_ui(!self.busy && self.tools.is_some(), |ui| {
                                    theme::studio_button(
                                        ui,
                                        theme::ButtonTone::Soft,
                                        Some(icons::Icon::Plus),
                                        None,
                                        "Import",
                                        Vec2::new(74.0, 26.0),
                                        26.0,
                                    )
                                })
                                .inner
                                .clicked()
                                && let Ok(paths) =
                                    platform_windows::choose_files(self.owner, false, false)
                            {
                                self.import(paths);
                            }
                        });
                    });
                    if self.editor.metadata().sources.is_empty() {
                        ui.add_space(16.0);
                        egui::Frame::new()
                            .fill(theme::RAIL)
                            .stroke(Stroke::new(1.0, theme::BORDER))
                            .corner_radius(egui::CornerRadius::same(10))
                            .inner_margin(egui::Margin::symmetric(14, 22))
                            .show(ui, |ui| {
                                ui.vertical_centered(|ui| {
                                    let (r, _) =
                                        ui.allocate_exact_size(Vec2::splat(26.0), Sense::hover());
                                    icons::paint(
                                        ui.painter(),
                                        r.center(),
                                        22.0,
                                        icons::Icon::Film,
                                        theme::MUTED,
                                    );
                                    ui.add_space(6.0);
                                    ui.label(
                                        egui::RichText::new("No clips yet")
                                            .size(13.0)
                                            .color(theme::TEXT),
                                    );
                                    ui.label(
                                        egui::RichText::new(
                                            "Drop video files here or click Import.",
                                        )
                                        .size(11.8)
                                        .color(theme::MUTED),
                                    );
                                });
                            });
                        return;
                    }
                    ui.add_space(8.0);
                    // Recessed borderless search bar with magnifier vector icon.
                    egui::Frame::new()
                        .fill(theme::RAIL)
                        .stroke(Stroke::new(1.0, theme::BORDER))
                        .corner_radius(egui::CornerRadius::same(8))
                        .inner_margin(egui::Margin::symmetric(8, 3))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                let (ico_r, _) =
                                    ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                                icons::paint(
                                    ui.painter(),
                                    ico_r.center(),
                                    12.5,
                                    icons::Icon::Search,
                                    theme::MUTED,
                                );
                                let clear = !self.search.is_empty();
                                let width = (ui.available_width()
                                    - if clear { 24.0 } else { 0.0 })
                                .max(1.0);
                                let response = ui.add_sized(
                                    Vec2::new(width, 22.0),
                                    egui::TextEdit::singleline(&mut self.search)
                                        .id(egui::Id::new("recording-search-input"))
                                        .frame(false)
                                        .hint_text("Search clips…")
                                        .desired_width(width),
                                );
                                self.controls.insert("recording-search", response.rect);
                                if response.has_focus()
                                    && ui.input_mut(|i| {
                                        i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)
                                    })
                                {
                                    self.search.clear();
                                    response.surrender_focus();
                                }
                                if clear
                                    && theme::icon_button(
                                        ui,
                                        icons::Icon::Close,
                                        "Clear search",
                                        theme::ButtonTone::Ghost,
                                        20.0,
                                    )
                                    .clicked()
                                {
                                    self.search.clear();
                                }
                            });
                        });

                    let search = self.search.to_lowercase();
                    let source_count = self.editor.metadata().sources.len();
                    let visible_ids: Vec<SourceId> = self
                        .editor
                        .metadata()
                        .sources
                        .iter()
                        .filter(|s| s.name().to_lowercase().contains(&search))
                        .map(|s| s.id)
                        .collect();
                    let first_source_id = self.editor.metadata().sources.first().map(|s| s.id);
                    let mut add_ids: Option<Vec<SourceId>> = None;
                    let mut remove_id: Option<SourceId> = None;

                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let can_add = !self.busy
                            && visible_ids
                                .iter()
                                .any(|id| Some(*id) == self.library_selected);
                        let add_btn = ui
                            .add_enabled_ui(can_add, |ui| {
                                theme::studio_button(
                                    ui,
                                    theme::ButtonTone::Ghost,
                                    Some(icons::Icon::Plus),
                                    None,
                                    "Add to timeline",
                                    Vec2::new(112.0, 24.0),
                                    24.0,
                                )
                            })
                            .inner;
                        self.controls.insert("add-selected", add_btn.rect);
                        if add_btn.clicked()
                            && let Some(id) = self.library_selected
                        {
                            add_ids = Some(vec![id]);
                        }
                        if source_count > 1 {
                            let all_btn = ui
                                .add_enabled_ui(!self.busy, |ui| {
                                    theme::studio_button(
                                        ui,
                                        theme::ButtonTone::Ghost,
                                        None,
                                        None,
                                        "Add all",
                                        Vec2::new(58.0, 24.0),
                                        24.0,
                                    )
                                })
                                .inner
                                .on_hover_text("Adds the complete library, including hidden search results, as one undoable edit");
                            self.controls.insert("add-all", all_btn.rect);
                            if all_btn.clicked() {
                                add_ids = Some(
                                    self.editor.metadata().sources.iter().map(|s| s.id).collect(),
                                );
                            }
                        }
                    });
                    if !search.is_empty() {
                        ui.label(
                            egui::RichText::new(format!(
                                "{} of {} clips",
                                visible_ids.len(),
                                source_count
                            ))
                            .small()
                            .color(theme::SECONDARY),
                        );
                    }
                    ui.add_space(4.0);
                    egui::ScrollArea::vertical().show_rows(
                        ui,
                        152.0,
                        visible_ids.len().max(1),
                        |ui, rows| {
                            if visible_ids.is_empty() {
                                ui.label(
                                    egui::RichText::new("No clips match your search.")
                                        .color(theme::SECONDARY),
                                );
                            }
                            ui.spacing_mut().item_spacing.y = 8.0;
                            for &source_id in visible_ids
                                .iter()
                                .skip(rows.start)
                                .take(rows.end - rows.start)
                            {
                                let Some(source) = self
                                    .editor
                                    .metadata()
                                    .sources
                                    .iter()
                                    .find(|s| s.id == source_id)
                                else {
                                    continue;
                                };
                                let name = source.name();
                                let fps = source.rate.fps().round() as u32;
                                let details = format!(
                                    "{} · {} × {} · {}fps · {}",
                                    time(source.duration),
                                    source.width,
                                    source.height,
                                    fps,
                                    if source.hdr() { "HDR" } else { "SDR" }
                                );
                                let meta_line = if source.hdr() {
                                    format!("{}p{} · HDR", source.height, fps)
                                } else {
                                    format!("{}p{} · SDR", source.height, fps)
                                };
                                let dur_str = time(source.duration);
                                let path_str = source.path.clone();
                                let card_w = ui.available_width();
                                let thumb_h = ((card_w - 14.0) * 9.0 / 16.0).clamp(72.0, 128.0);
                                let card_h = thumb_h + 52.0;
                                let (rect, response) = ui
                                    .push_id(("recording", source_id.0), |ui| {
                                        ui.allocate_exact_size(
                                            Vec2::new(card_w, card_h),
                                            Sense::click_and_drag(),
                                        )
                                    })
                                    .inner;
                                if first_source_id == Some(source_id) {
                                    self.controls.insert("first-recording", rect);
                                }
                                let selected = self.library_selected == Some(source_id);
                                response.widget_info(|| {
                                    egui::WidgetInfo::selected(
                                        egui::WidgetType::SelectableLabel,
                                        ui.is_enabled(),
                                        selected,
                                        format!("{name}, {details}"),
                                    )
                                });
                                let hover_t = ui.ctx().animate_bool_with_time(
                                    response.id.with("clip-h"),
                                    response.hovered(),
                                    0.12,
                                );
                                let painter = ui.painter();
                                let bg = if selected {
                                    theme::lerp_color(theme::SURFACE, theme::HOVER, hover_t * 0.4)
                                } else {
                                    theme::lerp_color(theme::SURFACE_SUBTLE, theme::HOVER, hover_t * 0.7)
                                };
                                let border = if selected {
                                    theme::BORDER_STRONG
                                } else {
                                    theme::lerp_color(theme::BORDER, theme::BORDER_STRONG, hover_t)
                                };
                                painter.rect(
                                    rect,
                                    9.0,
                                    bg,
                                    Stroke::new(1.0, border),
                                    egui::StrokeKind::Inside,
                                );
                                if selected {
                                    // Crisp left-edge cobalt indicator bar (Concept D signature).
                                    let bar = Rect::from_min_max(
                                        Pos2::new(rect.left() + 1.0, rect.top() + 8.0),
                                        Pos2::new(rect.left() + 3.5, rect.bottom() - 8.0),
                                    );
                                    painter.rect_filled(bar, 2.0, theme::ACCENT);
                                }
                                let thumbnail = Rect::from_min_size(
                                    rect.min + Vec2::new(7.0, 7.0),
                                    Vec2::new((card_w - 14.0).max(16.0), thumb_h),
                                );
                                painter.rect_filled(thumbnail, 6.0, Color32::BLACK);
                                if let Some(texture) = self.thumbnails.get(&source_id) {
                                    painter.image(
                                        texture.id(),
                                        thumbnail,
                                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                        Color32::WHITE,
                                    );
                                }
                                painter.rect_stroke(
                                    thumbnail,
                                    6.0,
                                    Stroke::new(1.0, theme::BORDER),
                                    egui::StrokeKind::Inside,
                                );
                                // Bottom-right dark duration badge overlaid on thumbnail.
                                let dur_galley = ui.fonts_mut(|f| {
                                    f.layout_no_wrap(
                                        dur_str,
                                        FontId::monospace(10.5),
                                        Color32::WHITE,
                                    )
                                });
                                let dur_rect = Rect::from_min_size(
                                    Pos2::new(
                                        thumbnail.right() - dur_galley.size().x - 12.0,
                                        thumbnail.bottom() - 20.0,
                                    ),
                                    Vec2::new(dur_galley.size().x + 8.0, 16.0),
                                );
                                painter.rect_filled(
                                    dur_rect,
                                    4.0,
                                    Color32::from_black_alpha(205),
                                );
                                painter.galley(
                                    Pos2::new(
                                        dur_rect.left() + 4.0,
                                        dur_rect.center().y - dur_galley.rect.center().y,
                                    ),
                                    dur_galley,
                                    Color32::WHITE,
                                );
                                // Title + subtle metadata below thumbnail.
                                let text_rect = Rect::from_min_max(
                                    Pos2::new(rect.left() + 9.0, thumbnail.bottom() + 6.0),
                                    Pos2::new(rect.right() - 8.0, rect.bottom() - 5.0),
                                );
                                let tp = painter.with_clip_rect(text_rect);
                                let title_galley = ui.fonts_mut(|f| {
                                    f.layout_no_wrap(
                                        name,
                                        FontId::new(
                                            12.5,
                                            egui::FontFamily::Name("ui-semibold".into()),
                                        ),
                                        theme::TEXT,
                                    )
                                });
                                tp.galley(text_rect.min, title_galley, theme::TEXT);
                                tp.text(
                                    Pos2::new(text_rect.left(), text_rect.top() + 17.0),
                                    Align2::LEFT_TOP,
                                    meta_line,
                                    FontId::proportional(11.0),
                                    theme::MUTED,
                                );
                                let response = response
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .on_hover_text(format!("{path_str}\n{details}"));
                                response.dnd_set_drag_payload(source_id);
                                if response.clicked() {
                                    self.library_selected = Some(source_id);
                                    self.library_preview = true;
                                    self.selected_audio = None;
                                    self.playing = false;
                                    self.seek(0.0);
                                }
                                if response.double_clicked() {
                                    add_ids = Some(vec![source_id]);
                                }
                                response.context_menu(|ui| {
                                    ui.spacing_mut().item_spacing.y = 2.0;
                                    if theme::menu_item(ui, "Add to timeline").clicked() {
                                        add_ids = Some(vec![source_id]);
                                        ui.close();
                                    }
                                    let reveal_path = PathBuf::from(&path_str);
                                    if theme::menu_item(ui, "Show in Explorer")
                                        .on_hover_text("Open this file's folder in Windows Explorer")
                                        .clicked()
                                    {
                                        if let Err(err) =
                                            platform_windows::reveal_in_explorer(&reveal_path)
                                        {
                                            self.fail(format!("Could not open Explorer: {err}"));
                                        }
                                        ui.close();
                                    }
                                    ui.separator();
                                    if theme::menu_item(ui, "Remove from project")
                                        .on_hover_text("Removes this recording and its timeline sections; the original file stays unchanged")
                                        .clicked()
                                    {
                                        remove_id = Some(source_id);
                                        ui.close();
                                    }
                                });
                            }
                        },
                    );
                    if let Some(ids) = add_ids {
                        self.add(ids);
                    }
                    if let Some(id) = remove_id {
                        let previous_sources = self.interpreted_sources();
                        self.editor.metadata_mut().view = self.current_view();
                        match remove_source(&mut self.editor, id) {
                            Ok(()) => {
                                self.playing = false;
                                self.stepping = None;
                                self.selected = None;
                                self.library_selected = None;
                                self.library_preview = false;
                                self.playhead = 0.0;
                                self.highlight.clear();
                                self.sync_source_caches(&previous_sources);
                                if self.editor.metadata().sources.is_empty() {
                                    self.clear_preview();
                                }
                                self.sync_selection();
                                self.update_dirty();
                                self.request_key.clear();
                            }
                            Err(error) => self.fail(error),
                        }
                    }
                });
                theme::paint_top_specular(ui.painter(), card.response.rect, 11.0);
            });
    }
}
