use super::*;
use std::path::Path;

#[derive(Default)]
pub(super) struct QuickClipDialog {
    pub open: bool,
    pub detected_folder: Option<PathBuf>,
    pub custom_folder: Option<PathBuf>,
    pub auto_apply: bool,
    pub status: Option<(String, bool)>, // (message, is_error)
    pub icon_texture: Option<(u32, Option<egui::TextureHandle>)>,
}

fn locate_stream_deck_icon() -> Option<PathBuf> {
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let bundled = dir.join("docs").join("images").join("stream-deck-icon.png");
        if bundled.is_file() {
            return Some(bundled);
        }
        // Development fallback when launched from Development/rust/target/{debug,release}.
        for ancestor in dir.ancestors().skip(1).take(5) {
            let dev = ancestor
                .join("docs")
                .join("images")
                .join("stream-deck-icon.png");
            if dev.is_file() {
                return Some(dev);
            }
        }
    }
    None
}

fn load_keycap_texture(ctx: &egui::Context, target_px: u32) -> Option<egui::TextureHandle> {
    let path = locate_stream_deck_icon()?;
    let bytes = std::fs::read(path).ok()?;
    let img = image::load_from_memory(&bytes)
        .ok()?
        .resize_exact(target_px, target_px, image::imageops::FilterType::Lanczos3)
        .to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let color = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
    Some(ctx.load_texture("stream-deck-keycap", color, egui::TextureOptions::LINEAR))
}

fn kbd_pill(ui: &mut egui::Ui, text: &str) {
    let font = FontId::monospace(11.5);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font.clone(), theme::TEXT);
    let cap_y = theme::cap_center_y(ui, font);
    let desired = Vec2::new((galley.size().x + 12.0).ceil(), 20.0);
    let (rect, _) = ui.allocate_exact_size(desired, Sense::hover());
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        painter.rect(
            rect,
            5.0,
            theme::SURFACE,
            Stroke::new(1.0, theme::BORDER_STRONG),
            egui::StrokeKind::Inside,
        );
        let ppp = ui.pixels_per_point();
        let ink = if galley.mesh_bounds.is_positive() {
            galley.mesh_bounds
        } else {
            galley.rect
        };
        let pos = Pos2::new(
            ((rect.center().x - ink.center().x) * ppp).round() / ppp,
            ((rect.center().y - cap_y) * ppp).round() / ppp,
        );
        painter.galley(pos, galley, theme::TEXT);
    }
}

fn status_badge(ui: &mut egui::Ui, text: &str, fg: Color32, bg: Color32, border: Color32) {
    let font = FontId::proportional(11.2);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font.clone(), fg);
    let cap_y = theme::cap_center_y(ui, font);
    let dot_d = 6.0;
    let gap = 6.0;
    let pad_x = 9.0;
    let width = (pad_x * 2.0 + dot_d + gap + galley.size().x).ceil();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 22.0), Sense::hover());
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        painter.rect(
            rect,
            11.0,
            bg,
            Stroke::new(1.0, border),
            egui::StrokeKind::Inside,
        );
        let dot_center = Pos2::new(rect.left() + pad_x + dot_d * 0.5, rect.center().y);
        painter.circle_filled(dot_center, dot_d * 0.5, fg);
        let ppp = ui.pixels_per_point();
        let pos = Pos2::new(
            ((rect.left() + pad_x + dot_d + gap) * ppp).round() / ppp,
            ((rect.center().y - cap_y) * ppp).round() / ppp,
        );
        painter.galley(pos, galley, fg);
    }
}

fn paint_step_circle(ui: &mut egui::Ui, num: &str) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
    let painter = ui.painter();
    painter.circle(
        rect.center(),
        9.5,
        theme::SELECTED,
        Stroke::new(1.0, theme::ACCENT.gamma_multiply(0.55)),
    );
    let font = FontId::proportional(11.0);
    let galley = ui
        .painter()
        .layout_no_wrap(num.to_owned(), font.clone(), theme::ACCENT_SOFT);
    let cap_y = theme::cap_center_y(ui, font);
    let ink = if galley.mesh_bounds.is_positive() {
        galley.mesh_bounds
    } else {
        galley.rect
    };
    let ppp = ui.pixels_per_point();
    let pos = Pos2::new(
        ((rect.center().x - ink.center().x) * ppp).round() / ppp,
        ((rect.center().y - cap_y) * ppp).round() / ppp,
    );
    painter.galley(pos, galley, theme::ACCENT_SOFT);
}

#[allow(clippy::too_many_arguments)]
fn mode_option_card(
    ui: &mut egui::Ui,
    id_salt: &str,
    selected: bool,
    amber: bool,
    title: &str,
    description: &str,
    width: f32,
) -> egui::Response {
    let (rect, response) = ui
        .push_id(id_salt, |ui| {
            ui.allocate_exact_size(Vec2::new(width, 96.0), Sense::click())
        })
        .inner;
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::RadioButton,
            ui.is_enabled(),
            selected,
            title,
        )
    });
    if ui.is_rect_visible(rect) {
        let hover_t =
            ui.ctx()
                .animate_bool_with_time(response.id.with("mc-h"), response.hovered(), 0.12);
        let sel_t = ui
            .ctx()
            .animate_bool_with_time(response.id.with("mc-s"), selected, 0.14);
        let accent = if amber { theme::SUGGEST } else { theme::ACCENT };
        let active_bg = if amber {
            theme::SUGGEST_SURFACE
        } else {
            theme::SELECTED
        };
        let fill = theme::lerp_color(
            theme::lerp_color(theme::RAIL, theme::SURFACE_SUBTLE, hover_t),
            active_bg,
            sel_t,
        );
        let border = theme::lerp_color(
            theme::lerp_color(theme::BORDER, theme::BORDER_STRONG, hover_t),
            accent.gamma_multiply(0.75),
            sel_t,
        );
        let painter = ui.painter();
        painter.rect(
            rect,
            10.0,
            fill,
            Stroke::new(if selected { 1.25 } else { 1.0 }, border),
            egui::StrokeKind::Inside,
        );
        if selected {
            theme::paint_top_specular(painter, rect, 10.0);
        }
        let pad_x = 14.0;
        let mut title_x = rect.left() + pad_x;
        let title_y = rect.top() + 21.0;
        if amber {
            icons::paint(
                painter,
                Pos2::new(title_x + 5.5, title_y),
                12.0,
                icons::Icon::Sparkle,
                if selected {
                    theme::SUGGEST
                } else {
                    theme::SECONDARY
                },
            );
            title_x += 17.0;
        }
        let title_font = FontId::new(13.0, egui::FontFamily::Name("ui-semibold".into()));
        let title_galley =
            painter.layout_no_wrap(title.to_owned(), title_font.clone(), theme::TEXT);
        let title_cap = theme::cap_center_y(ui, title_font);
        let ppp = ui.pixels_per_point();
        painter.galley(
            Pos2::new(
                (title_x * ppp).round() / ppp,
                ((title_y - title_cap) * ppp).round() / ppp,
            ),
            title_galley,
            theme::TEXT,
        );
        // Custom animated radio indicator on top right.
        let dot_center = Pos2::new(rect.right() - 19.0, title_y);
        painter.circle_stroke(
            dot_center,
            7.0,
            Stroke::new(1.5, theme::lerp_color(theme::BORDER_STRONG, accent, sel_t)),
        );
        if sel_t > 0.02 {
            painter.circle_filled(dot_center, 3.6 * sel_t, accent);
        }
        let desc_w = (rect.width() - pad_x * 2.0).max(40.0);
        let desc_job = egui::text::LayoutJob::simple(
            description.to_owned(),
            FontId::proportional(11.8),
            theme::SECONDARY,
            desc_w,
        );
        let desc_galley = ui.fonts_mut(|f| f.layout_job(desc_job));
        painter.galley(
            Pos2::new(rect.left() + pad_x, rect.top() + 38.0),
            desc_galley,
            theme::SECONDARY,
        );
    }
    response
}

impl EditorApp {
    pub(super) fn open_quick_clip_setup(&mut self) {
        self.quick_clip.detected_folder = platform_windows::default_capture_directory();
        self.quick_clip.status = None;
        self.quick_clip.open = true;
    }

    pub(super) fn quick_clip_modal(&mut self, ctx: &egui::Context) {
        if !self.quick_clip.open {
            return;
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            self.quick_clip.open = false;
            return;
        }
        let target_px = (40.0 * ctx.pixels_per_point()).round().clamp(40.0, 160.0) as u32;
        if self
            .quick_clip
            .icon_texture
            .as_ref()
            .is_none_or(|(px, _)| *px != target_px)
        {
            self.quick_clip.icon_texture = Some((target_px, load_keycap_texture(ctx, target_px)));
        }

        let mut close = false;
        let mut pick_folder = false;
        let mut create_shortcut = false;
        let mut copy_command = false;
        let mut open_icon_folder = false;

        let modal = egui::Modal::new(egui::Id::new("quick-clip-setup"))
            .frame(theme::modal_card_frame())
            .backdrop_color(Color32::from_black_alpha(175));
        let modal_resp = modal.show(ctx, |ui| {
            ui.set_width(510.0);
            ui.spacing_mut().item_spacing = Vec2::new(8.0, 10.0);

            // Header with live OLED keycap icon + close X
            ui.horizontal(|ui| {
                let (key_rect, _) = ui.allocate_exact_size(Vec2::splat(44.0), Sense::hover());
                ui.painter().rect(
                    key_rect,
                    10.0,
                    Color32::BLACK,
                    Stroke::new(1.0, theme::BORDER_STRONG),
                    egui::StrokeKind::Inside,
                );
                if let Some((_, Some(tex))) = &self.quick_clip.icon_texture {
                    ui.painter().image(
                        tex.id(),
                        key_rect.shrink(2.0),
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        Color32::WHITE,
                    );
                } else {
                    icons::paint(
                        ui.painter(),
                        key_rect.center(),
                        20.0,
                        icons::Icon::Sparkle,
                        theme::SUGGEST,
                    );
                }
                ui.add_space(4.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.label(
                        egui::RichText::new("Stream Deck Quick-Clip Setup")
                            .font(FontId::new(
                                16.0,
                                egui::FontFamily::Name("ui-semibold".into()),
                            ))
                            .color(theme::TEXT),
                    );
                    ui.label(
                        egui::RichText::new(
                            "Catch new Shadowplay replays quietly in the background without leaving your game.",
                        )
                        .size(12.2)
                        .color(theme::SECONDARY),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                    if theme::icon_button(
                        ui,
                        icons::Icon::Close,
                        "Close",
                        theme::ButtonTone::Ghost,
                        28.0,
                    )
                    .clicked()
                    {
                        close = true;
                    }
                });
            });

            // Section 1: Capture Folder
            ui.add_space(2.0);
            ui.allocate_ui_with_layout(
                Vec2::new(ui.available_width(), 22.0),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.label(
                        egui::RichText::new("CAPTURE FOLDER")
                            .size(11.0)
                            .color(theme::MUTED),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let is_custom = self.quick_clip.custom_folder.is_some();
                        let (badge_text, badge_fg, badge_bg, badge_border) = if is_custom {
                            (
                                "Custom folder",
                                theme::ACCENT_SOFT,
                                theme::SELECTED,
                                theme::ACCENT.gamma_multiply(0.45),
                            )
                        } else if self.quick_clip.detected_folder.is_some() {
                            (
                                "Auto-detected",
                                theme::SUCCESS,
                                theme::SUCCESS_SURFACE,
                                theme::SUCCESS.gamma_multiply(0.35),
                            )
                        } else {
                            (
                                "Auto-detect",
                                theme::SECONDARY,
                                theme::SURFACE_SUBTLE,
                                theme::BORDER,
                            )
                        };
                        status_badge(ui, badge_text, badge_fg, badge_bg, badge_border);
                    });
                },
            );

            let folder_display = match (
                &self.quick_clip.custom_folder,
                &self.quick_clip.detected_folder,
            ) {
                (Some(custom), _) => custom.display().to_string(),
                (None, Some(detected)) => detected.display().to_string(),
                (None, None) => "Windows Videos / Shadowplay folder".into(),
            };
            let bar_w = ui.available_width();
            let (bar_rect, _) = ui.allocate_exact_size(Vec2::new(bar_w, 40.0), Sense::hover());
            ui.painter().rect(
                bar_rect,
                9.0,
                theme::RAIL,
                Stroke::new(1.0, theme::BORDER),
                egui::StrokeKind::Inside,
            );
            let icon_center = Pos2::new(bar_rect.left() + 20.0, bar_rect.center().y);
            icons::paint(
                ui.painter(),
                icon_center,
                14.5,
                icons::Icon::Folder,
                theme::ACCENT_SOFT,
            );
            let has_custom = self.quick_clip.custom_folder.is_some();
            let buttons_reserve = if has_custom { 142.0 } else { 88.0 };
            let text_left = bar_rect.left() + 36.0;
            let text_right = (bar_rect.right() - buttons_reserve).max(text_left + 40.0);
            let text_rect = Rect::from_min_max(
                Pos2::new(text_left, bar_rect.top()),
                Pos2::new(text_right, bar_rect.bottom()),
            );
            let path_font = FontId::monospace(12.2);
            let path_cap = theme::cap_center_y(ui, path_font.clone());
            let path_galley = ui.fonts_mut(|f| {
                let mut job = egui::text::LayoutJob::single_section(
                    folder_display.clone(),
                    egui::TextFormat::simple(path_font, theme::TEXT),
                );
                job.wrap = egui::text::TextWrapping {
                    max_width: text_rect.width(),
                    max_rows: 1,
                    break_anywhere: true,
                    overflow_character: Some('…'),
                };
                f.layout_job(job)
            });
            let ppp = ui.pixels_per_point();
            let path_pos = Pos2::new(
                (text_left * ppp).round() / ppp,
                ((bar_rect.center().y - path_cap) * ppp).round() / ppp,
            );
            ui.painter()
                .with_clip_rect(text_rect)
                .galley(path_pos, path_galley, theme::TEXT);
            ui.interact(
                text_rect,
                ui.make_persistent_id("quick-clip-folder-path"),
                Sense::hover(),
            )
            .on_hover_text(&folder_display);
            let btn_area = Rect::from_min_max(
                Pos2::new(text_right, bar_rect.top()),
                Pos2::new(bar_rect.right() - 8.0, bar_rect.bottom()),
            );
            ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(btn_area)
                    .layout(egui::Layout::right_to_left(egui::Align::Center)),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if theme::studio_button(
                        ui,
                        theme::ButtonTone::Soft,
                        None,
                        None,
                        "Choose…",
                        Vec2::new(72.0, 26.0),
                        26.0,
                    )
                    .clicked()
                    {
                        pick_folder = true;
                    }
                    if has_custom
                        && theme::studio_button(
                            ui,
                            theme::ButtonTone::Ghost,
                            None,
                            None,
                            "Auto",
                            Vec2::new(48.0, 26.0),
                            26.0,
                        )
                        .on_hover_text("Switch back to automatic Shadowplay folder detection")
                        .clicked()
                    {
                        self.quick_clip.custom_folder = None;
                        self.quick_clip.status = None;
                    }
                },
            );

            // Section 2: Behavior Mode Cards
            ui.add_space(2.0);
            ui.label(
                egui::RichText::new("WHEN A NEW CLIP IS CAUGHT")
                    .size(11.0)
                    .color(theme::MUTED),
            );
            ui.horizontal(|ui| {
                let card_w = ((ui.available_width() - 8.0) * 0.5).max(160.0);
                if mode_option_card(
                    ui,
                    "mode-stage-review",
                    !self.quick_clip.auto_apply,
                    true,
                    "Stage for review",
                    "Parks the preview at the highlight start. Press Space to watch, tweak handles, or Accept.",
                    card_w,
                )
                .clicked()
                {
                    self.quick_clip.auto_apply = false;
                }
                if mode_option_card(
                    ui,
                    "mode-auto-trim",
                    self.quick_clip.auto_apply,
                    false,
                    "Auto-trim highlight",
                    "Applies the best moment automatically. Press Ctrl+Z anytime to restore the full clip.",
                    card_w,
                )
                .clicked()
                {
                    self.quick_clip.auto_apply = true;
                }
            });

            // Section 3: 2-Step Multi Action Guide + Open Icon Folder
            ui.add_space(2.0);
            ui.label(
                egui::RichText::new("STREAM DECK MULTI ACTION")
                    .size(11.0)
                    .color(theme::MUTED),
            );
            egui::Frame::new()
                .fill(theme::RAIL)
                .stroke(Stroke::new(1.0, theme::BORDER))
                .corner_radius(egui::CornerRadius::same(10))
                .inner_margin(egui::Margin::symmetric(12, 10))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 7.0;
                    ui.horizontal_wrapped(|ui| {
                        paint_step_circle(ui, "1");
                        ui.label(
                            egui::RichText::new("Drag ")
                                .size(12.2)
                                .color(theme::SECONDARY),
                        );
                        kbd_pill(ui, "Multi Action");
                        ui.label(
                            egui::RichText::new(" onto an empty Stream Deck key and open it.")
                                .size(12.2)
                                .color(theme::SECONDARY),
                        );
                    });
                    ui.horizontal(|ui| {
                        paint_step_circle(ui, "2");
                        ui.label(
                            egui::RichText::new("Add System → Hotkey set to your Instant Replay shortcut (")
                                .size(12.2)
                                .color(theme::SECONDARY),
                        );
                        kbd_pill(ui, "Alt+F10");
                        ui.label(egui::RichText::new(").").size(12.2).color(theme::SECONDARY));
                    });
                    ui.horizontal_wrapped(|ui| {
                        paint_step_circle(ui, "3");
                        ui.label(
                            egui::RichText::new(
                                "Add System → Open pointing to the shortcut you save below, or paste the copied command.",
                            )
                            .size(12.2)
                            .color(theme::SECONDARY),
                        );
                    });
                    theme::hairline(ui);
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("Key icon:")
                                .size(12.0)
                                .color(theme::MUTED),
                        );
                        kbd_pill(ui, r"docs\images\stream-deck-icon.png");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if theme::studio_button(
                                ui,
                                theme::ButtonTone::Ghost,
                                Some(icons::Icon::External),
                                None,
                                "Open folder",
                                Vec2::new(96.0, 24.0),
                                24.0,
                            )
                            .on_hover_text(
                                "Open File Explorer with stream-deck-icon.png selected",
                            )
                            .clicked()
                            {
                                open_icon_folder = true;
                            }
                        });
                    });
                    theme::hairline(ui);
                    ui.label(
                        egui::RichText::new(
                            "Saved shortcuts automatically update to point at newer versions when you launch an update.",
                        )
                        .size(11.4)
                        .color(theme::MUTED),
                    );
                });

            if let Some((status, is_error)) = &self.quick_clip.status {
                let (fg, bg, border) = if *is_error {
                    (
                        theme::SUGGEST_TEXT,
                        theme::SUGGEST_SURFACE,
                        theme::SUGGEST.gamma_multiply(0.5),
                    )
                } else {
                    (
                        theme::SUCCESS,
                        theme::SUCCESS_SURFACE,
                        theme::SUCCESS.gamma_multiply(0.38),
                    )
                };
                egui::Frame::new()
                    .fill(bg)
                    .stroke(Stroke::new(1.0, border))
                    .corner_radius(egui::CornerRadius::same(8))
                    .inner_margin(egui::Margin::symmetric(10, 7))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let (ico_r, _) =
                                ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                            icons::paint(
                                ui.painter(),
                                ico_r.center(),
                                13.0,
                                if *is_error {
                                    icons::Icon::Close
                                } else {
                                    icons::Icon::Check
                                },
                                fg,
                            );
                            ui.add(
                                egui::Label::new(egui::RichText::new(status).size(12.2).color(fg))
                                    .wrap(),
                            );
                        });
                    });
            }

            // Footer CTAs
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                if theme::studio_button(
                    ui,
                    theme::ButtonTone::Primary,
                    Some(icons::Icon::Link),
                    None,
                    "Save shortcut…",
                    Vec2::new(146.0, 32.0),
                    32.0,
                )
                .on_hover_text("Choose where to save the Windows .lnk shortcut for Stream Deck")
                .clicked()
                {
                    create_shortcut = true;
                }
                if theme::studio_button(
                    ui,
                    theme::ButtonTone::Soft,
                    Some(icons::Icon::Copy),
                    None,
                    "Copy command",
                    Vec2::new(124.0, 32.0),
                    32.0,
                )
                .clicked()
                {
                    copy_command = true;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if theme::studio_button(
                        ui,
                        theme::ButtonTone::Ghost,
                        None,
                        None,
                        "Done",
                        Vec2::new(62.0, 32.0),
                        32.0,
                    )
                    .clicked()
                    {
                        close = true;
                    }
                });
            });
        });
        // Paint subtle top specular edge across the modal card.
        theme::paint_top_specular(
            &ctx.layer_painter(modal_resp.response.layer_id),
            modal_resp.response.rect,
            14.0,
        );

        if pick_folder {
            match platform_windows::choose_folder(self.owner, "Select capture recordings folder") {
                Ok(Some(folder)) => {
                    self.quick_clip.custom_folder = Some(folder);
                    self.quick_clip.status = None;
                }
                Ok(None) => {}
                Err(error) => {
                    self.quick_clip.status =
                        Some((format!("Could not open folder picker: {error}"), true));
                }
            }
        }
        if open_icon_folder {
            match locate_stream_deck_icon() {
                Some(path) => match platform_windows::reveal_in_explorer(&path) {
                    Ok(()) => {
                        self.quick_clip.status = Some((
                            "Opened Explorer with stream-deck-icon.png highlighted.".into(),
                            false,
                        ));
                    }
                    Err(error) => {
                        self.quick_clip.status =
                            Some((format!("Could not open File Explorer: {error}"), true));
                    }
                },
                None => {
                    self.quick_clip.status = Some((
                        "Could not find docs\\images\\stream-deck-icon.png beside the app.".into(),
                        true,
                    ));
                }
            }
        }
        if create_shortcut {
            match std::env::current_exe() {
                Ok(exe) => {
                    let default_dir = exe
                        .parent()
                        .map(Path::to_path_buf)
                        .or_else(platform_windows::desktop_directory);
                    match platform_windows::choose_shortcut_save_path(
                        self.owner,
                        default_dir.as_deref(),
                        "Quick Clip - Simple Video Editor.lnk",
                    ) {
                        Ok(Some(shortcut_path)) => {
                            let arguments = crate::startup::quick_clip_arguments(
                                self.quick_clip.custom_folder.as_deref(),
                                self.quick_clip.auto_apply,
                            );
                            let working_dir = exe
                                .parent()
                                .or_else(|| shortcut_path.parent())
                                .unwrap_or_else(|| Path::new("."));
                            match platform_windows::create_shortcut(
                                &shortcut_path,
                                &exe,
                                &arguments,
                                working_dir,
                                "Catch the latest capture clip in the background with Simple Video Editor",
                            ) {
                                Ok(()) => {
                                    if let Some(root) = crate::startup::quick_clip_inbox_root() {
                                        crate::startup::register_quick_clip_shortcut(
                                            &root,
                                            crate::startup::RegisteredShortcut {
                                                path: shortcut_path.clone(),
                                                target_exe: exe.clone(),
                                                version: env!("CARGO_PKG_VERSION").into(),
                                                custom_folder: self
                                                    .quick_clip
                                                    .custom_folder
                                                    .clone(),
                                                auto_apply: self.quick_clip.auto_apply,
                                            },
                                        );
                                    }
                                    self.quick_clip.status = Some((
                                        format!("Saved shortcut: {}", shortcut_path.display()),
                                        false,
                                    ));
                                }
                                Err(error) => {
                                    self.quick_clip.status =
                                        Some((format!("Could not create shortcut: {error}"), true));
                                }
                            }
                        }
                        Ok(None) => {}
                        Err(error) => {
                            self.quick_clip.status =
                                Some((format!("Could not open save dialog: {error}"), true));
                        }
                    }
                }
                Err(error) => {
                    self.quick_clip.status = Some((
                        format!("Could not locate the editor executable: {error}"),
                        true,
                    ));
                }
            }
        }
        if copy_command {
            match std::env::current_exe() {
                Ok(exe) => {
                    let command = crate::startup::quick_clip_command(
                        &exe,
                        self.quick_clip.custom_folder.as_deref(),
                        self.quick_clip.auto_apply,
                    );
                    ctx.copy_text(command);
                    self.quick_clip.status =
                        Some(("Copied Stream Deck command to clipboard.".into(), false));
                }
                Err(error) => {
                    self.quick_clip.status = Some((
                        format!("Could not locate the editor executable: {error}"),
                        true,
                    ));
                }
            }
        }
        if close {
            self.quick_clip.open = false;
        }
    }
}
