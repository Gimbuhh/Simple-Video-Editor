use super::*;

// Color-neutral Studio Craft obsidian palette so surrounding chrome never
// biases perceived SDR/HDR video color while preserving >= 4.5:1 text contrast.
pub(super) const CANVAS: Color32 = Color32::from_rgb(7, 8, 11);
pub(super) const PANEL: Color32 = Color32::from_rgb(18, 20, 26);
pub(super) const RAIL: Color32 = Color32::from_rgb(12, 14, 18);
pub(super) const SURFACE: Color32 = Color32::from_rgb(26, 29, 37);
pub(super) const SURFACE_SUBTLE: Color32 = Color32::from_rgb(21, 24, 31);
pub(super) const HOVER: Color32 = Color32::from_rgb(36, 40, 51);
pub(super) const BORDER: Color32 = Color32::from_rgb(35, 39, 48);
pub(super) const BORDER_STRONG: Color32 = Color32::from_rgb(56, 62, 76);
pub(super) const BORDER_TOP: Color32 = Color32::from_rgba_premultiplied(20, 20, 20, 20);
pub(super) const TEXT: Color32 = Color32::from_rgb(242, 244, 248);
pub(super) const SECONDARY: Color32 = Color32::from_rgb(154, 163, 178);
pub(super) const MUTED: Color32 = Color32::from_rgb(102, 111, 128);
pub(super) const ACCENT: Color32 = Color32::from_rgb(59, 130, 246);
pub(super) const ACCENT_SOFT: Color32 = Color32::from_rgb(96, 165, 250);
pub(super) const PRIMARY: Color32 = Color32::from_rgb(37, 99, 235);
pub(super) const PRIMARY_TOP: Color32 = Color32::from_rgb(59, 130, 246);
pub(super) const PRIMARY_HOVER: Color32 = Color32::from_rgb(79, 143, 248);
pub(super) const SELECTED: Color32 = Color32::from_rgb(24, 35, 54);
pub(super) const AUDIO: Color32 = Color32::from_rgb(16, 22, 33);
pub(super) const WAVE: Color32 = Color32::from_rgb(107, 168, 245);
pub(super) const SUGGEST: Color32 = Color32::from_rgb(245, 166, 35);
pub(super) const SUGGEST_TEXT: Color32 = Color32::from_rgb(252, 211, 141);
pub(super) const SUGGEST_SURFACE: Color32 = Color32::from_rgb(42, 32, 16);
pub(super) const SUCCESS: Color32 = Color32::from_rgb(74, 222, 128);
pub(super) const SUCCESS_SURFACE: Color32 = Color32::from_rgb(16, 38, 25);
pub(super) const PLAYHEAD: Color32 = Color32::from_rgb(244, 246, 250);

pub(super) fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix =
        |x: u8, y: u8| -> u8 { (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8 };
    Color32::from_rgba_unmultiplied(
        mix(a.r(), b.r()),
        mix(a.g(), b.g()),
        mix(a.b(), b.b()),
        mix(a.a(), b.a()),
    )
}

/// Outer obsidian gutter wrapper for SidePanel / TopBottomPanel so inner
/// `studio_card` surfaces float cleanly with rounded corners and soft depth.
pub(super) fn canvas_gutter(margin: egui::Margin) -> egui::Frame {
    egui::Frame::new().fill(CANVAS).inner_margin(margin)
}

/// Floating Studio Craft card with rounded corners, subtle hairline border,
/// and soft elevation shadow.
pub(super) fn studio_card_frame(padding: egui::Margin) -> egui::Frame {
    egui::Frame::new()
        .fill(PANEL)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(egui::CornerRadius::same(11))
        .inner_margin(padding)
        .shadow(egui::Shadow {
            offset: [0, 3],
            blur: 12,
            spread: 0,
            color: Color32::from_black_alpha(72),
        })
}

/// Modal card frame matching Studio Craft dialogs.
pub(super) fn modal_card_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(PANEL)
        .stroke(Stroke::new(1.0, BORDER_STRONG))
        .corner_radius(egui::CornerRadius::same(14))
        .inner_margin(egui::Margin::symmetric(20, 18))
        .shadow(egui::Shadow {
            offset: [0, 14],
            blur: 36,
            spread: 0,
            color: Color32::from_black_alpha(160),
        })
}

/// Paints a crisp 1 px top-edge specular highlight across a rounded card.
pub(super) fn paint_top_specular(painter: &egui::Painter, rect: Rect, radius: f32) {
    let inset = radius.min(rect.width() * 0.45);
    painter.line_segment(
        [
            Pos2::new(rect.left() + inset, rect.top() + 0.5),
            Pos2::new(rect.right() - inset, rect.top() + 0.5),
        ],
        Stroke::new(1.0, BORDER_TOP),
    );
}

pub(super) fn top_bar_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(PANEL)
        .inner_margin(egui::Margin::symmetric(12, 7))
}

pub(super) fn configure(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let mut heading = egui::FontFamily::Proportional;
    // Use installed Windows fonts without redistributing their files. The
    // bundled egui fonts remain the fallback on machines without these faces.
    if let Some(windows) = std::env::var_os("WINDIR") {
        let directory = PathBuf::from(windows).join("Fonts");
        for (name, file, family) in [
            ("windows-ui", "segoeui.ttf", egui::FontFamily::Proportional),
            (
                "windows-semibold",
                "seguisb.ttf",
                egui::FontFamily::Name("ui-semibold".into()),
            ),
            ("windows-mono", "consola.ttf", egui::FontFamily::Monospace),
        ] {
            if let Ok(bytes) = std::fs::read(directory.join(file)) {
                fonts
                    .font_data
                    .insert(name.into(), egui::FontData::from_owned(bytes).into());
                let fallback = fonts.families[&egui::FontFamily::Proportional].clone();
                fonts
                    .families
                    .entry(family.clone())
                    .or_insert(fallback)
                    .insert(0, name.into());
                if name == "windows-semibold" {
                    heading = family;
                }
            }
        }
    }
    ctx.set_fonts(fonts);
    let mut style = (*ctx.style()).clone();
    style
        .text_styles
        .insert(egui::TextStyle::Body, FontId::proportional(14.0));
    style
        .text_styles
        .insert(egui::TextStyle::Button, FontId::proportional(14.0));
    style
        .text_styles
        .insert(egui::TextStyle::Small, FontId::proportional(12.5));
    style
        .text_styles
        .insert(egui::TextStyle::Monospace, FontId::monospace(13.0));
    style
        .text_styles
        .insert(egui::TextStyle::Heading, FontId::new(15.0, heading));
    style.spacing.item_spacing = Vec2::new(8.0, 8.0);
    style.spacing.button_padding = Vec2::new(10.0, 6.0);
    style.spacing.interact_size = Vec2::new(36.0, 20.0);
    style.spacing.slider_rail_height = 4.0;
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = PANEL;
    visuals.window_fill = PANEL;
    visuals.window_stroke = Stroke::new(1.0, BORDER_STRONG);
    visuals.window_corner_radius = egui::CornerRadius::same(12);
    visuals.menu_corner_radius = egui::CornerRadius::same(10);
    visuals.extreme_bg_color = RAIL;
    visuals.text_edit_bg_color = Some(RAIL);
    visuals.weak_text_color = Some(SECONDARY);
    visuals.selection.bg_fill = SELECTED;
    visuals.selection.stroke = Stroke::new(1.25, ACCENT);
    visuals.hyperlink_color = ACCENT;
    visuals.button_frame = true;
    visuals.collapsing_header_frame = false;
    visuals.disabled_alpha = 0.42;
    visuals.popup_shadow = egui::Shadow {
        offset: [0, 8],
        blur: 24,
        spread: 0,
        color: Color32::from_black_alpha(150),
    };
    for widget in [
        &mut visuals.widgets.noninteractive,
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        widget.bg_fill = SURFACE;
        widget.weak_bg_fill = SURFACE_SUBTLE;
        widget.bg_stroke = Stroke::new(1.0, BORDER);
        widget.fg_stroke = Stroke::new(1.0, TEXT);
        widget.corner_radius = egui::CornerRadius::same(7);
        widget.expansion = 0.0;
    }
    visuals.widgets.noninteractive.bg_fill = PANEL;
    visuals.widgets.noninteractive.weak_bg_fill = Color32::TRANSPARENT;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER);
    visuals.widgets.hovered.weak_bg_fill = HOVER;
    visuals.widgets.hovered.bg_fill = HOVER;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, BORDER_STRONG);
    visuals.widgets.active.weak_bg_fill = SELECTED;
    visuals.widgets.active.bg_fill = SELECTED;
    visuals.widgets.active.bg_stroke = Stroke::new(1.25, ACCENT);
    visuals.widgets.open.weak_bg_fill = SELECTED;
    visuals.widgets.open.bg_fill = SELECTED;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0, ACCENT);
    style.visuals = visuals;
    ctx.set_style(style);
}

// Center the painted glyphs, not the font's advance/line box. Font bearings
// and unused ascent/descent otherwise make a mathematically centered label drift.
#[cfg(test)]
pub(super) struct ActionButton {
    text: egui::WidgetText,
    fill: Option<Color32>,
    stroke: Option<Stroke>,
    frame: Option<bool>,
    min_size: Vec2,
    row_baseline: bool,
}
#[cfg(test)]
pub(super) fn button(text: impl Into<egui::WidgetText>) -> ActionButton {
    ActionButton {
        text: text.into(),
        fill: None,
        stroke: None,
        frame: None,
        min_size: Vec2::ZERO,
        row_baseline: false,
    }
}
/// Inline text actions share the same line metrics as adjacent labels.
#[cfg(test)]
pub(super) fn row_button(text: impl Into<egui::WidgetText>) -> ActionButton {
    ActionButton {
        row_baseline: true,
        ..button(text)
    }
}
pub(super) fn action_row<R>(
    ui: &mut egui::Ui,
    contents: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<R> {
    ui.scope(|ui| {
        // Reserve the final height before placing labels/spinners. Growing a
        // horizontal row after its first label otherwise lowers later buttons.
        // Use laid-out line height: font metrics alone omit galley rounding
        // at fractional DPI and can leave the first label one pixel higher.
        let line_height = egui::WidgetText::from("Mg")
            .into_galley(ui, None, f32::INFINITY, egui::TextStyle::Button)
            .size()
            .y;
        ui.spacing_mut().interact_size.y = ui
            .spacing()
            .interact_size
            .y
            .max(line_height + 2.0 * ui.spacing().button_padding.y);
        ui.horizontal(contents)
    })
    .inner
}
#[cfg(test)]
impl ActionButton {
    pub(super) fn fill(mut self, fill: Color32) -> Self {
        self.fill = Some(fill);
        self
    }
    pub(super) fn stroke(mut self, stroke: Stroke) -> Self {
        self.stroke = Some(stroke);
        self.frame = Some(true);
        self
    }
    pub(super) fn min_size(mut self, size: Vec2) -> Self {
        self.min_size = size;
        self
    }
}
#[cfg(test)]
impl egui::Widget for ActionButton {
    fn ui(self, ui: &mut egui::Ui) -> egui::Response {
        let padding = if self.frame.unwrap_or(ui.visuals().button_frame) {
            ui.spacing().button_padding
        } else {
            Vec2::ZERO
        };
        let galley = self.text.into_galley(
            ui,
            None,
            (ui.available_width() - 2.0 * padding.x).max(0.0),
            egui::TextStyle::Button,
        );
        let slot = ui.next_auto_id().with("action-label");
        let mut button =
            egui::Button::new(egui::Atom::custom(slot, galley.size())).min_size(self.min_size);
        if let Some(fill) = self.fill {
            button = button.fill(fill);
        }
        if let Some(stroke) = self.stroke {
            button = button.stroke(stroke);
        }
        if let Some(frame) = self.frame {
            button = button.frame(frame);
        }
        // Keep egui's input, focus, disabled rendering, frames and hit testing.
        let response = button.atom_ui(ui).response;
        paint_button_label(ui, &response, galley, self.row_baseline);
        response
    }
}

#[cfg(test)]
pub(super) fn menu_button<R>(
    ui: &mut egui::Ui,
    text: impl Into<egui::WidgetText>,
    contents: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<Option<R>> {
    let galley = text.into().into_galley(
        ui,
        None,
        (ui.available_width() - 2.0 * ui.spacing().button_padding.x).max(0.0),
        egui::TextStyle::Button,
    );
    let slot = ui.next_auto_id().with("menu-label");
    let menu = ui.menu_button(egui::Atom::custom(slot, galley.size()), contents);
    paint_button_label(ui, &menu.response, galley, false);
    menu
}

#[cfg(test)]
fn paint_button_label(
    ui: &egui::Ui,
    response: &egui::Response,
    galley: Arc<egui::Galley>,
    row_baseline: bool,
) {
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), galley.text())
    });
    if ui.is_rect_visible(response.rect) {
        let ink = if galley.mesh_bounds.is_positive() {
            galley.mesh_bounds
        } else {
            galley.rect
        };
        let origin = Pos2::new(
            response.rect.center().x - ink.center().x,
            response.rect.center().y
                - if row_baseline {
                    galley.rect.center().y
                } else {
                    ink.center().y
                },
        );
        let ppp = ui.pixels_per_point();
        let origin = Pos2::new(
            (origin.x * ppp).round() / ppp,
            (origin.y * ppp).round() / ppp,
        );
        ui.painter()
            .galley(origin, galley, ui.style().interact(response).text_color());
    }
}

/// Compact studio toggle pill (replaces raw checkboxes in toolbars/headers)
/// while retaining standard checkbox accessibility semantics.
pub(super) fn toggle_pill(ui: &mut egui::Ui, checked: &mut bool, label: &str) -> egui::Response {
    let galley = egui::WidgetText::from(label).into_galley(
        ui,
        Some(egui::TextWrapMode::Extend),
        f32::INFINITY,
        egui::TextStyle::Small,
    );
    let dot_space = 14.0;
    let pad = Vec2::new(9.0, 4.0);
    let size = Vec2::new(
        galley.size().x + dot_space + pad.x * 2.0,
        (galley.size().y + pad.y * 2.0).max(24.0),
    );
    let (rect, mut response) = ui.allocate_exact_size(size, Sense::click());
    if response.clicked() {
        *checked = !*checked;
        response.mark_changed();
    }
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, ui.is_enabled(), *checked, label)
    });
    if ui.is_rect_visible(rect) {
        let enabled = ui.is_enabled();
        let hover_t = ui.ctx().animate_bool_with_time(
            response.id.with("pill-hover"),
            response.hovered() && enabled,
            0.12,
        );
        let checked_t =
            ui.ctx()
                .animate_bool_with_time(response.id.with("pill-checked"), *checked, 0.14);
        let fill = lerp_color(
            lerp_color(Color32::TRANSPARENT, HOVER, hover_t * 0.85),
            lerp_color(SELECTED, Color32::from_rgb(33, 49, 72), hover_t),
            checked_t,
        );
        let border = lerp_color(
            lerp_color(BORDER.gamma_multiply(0.7), BORDER_STRONG, hover_t),
            ACCENT.gamma_multiply(if enabled { 0.85 } else { 0.45 }),
            checked_t,
        );
        let painter = ui.painter();
        painter.rect(
            rect,
            12.0,
            fill,
            Stroke::new(1.0, border),
            egui::StrokeKind::Inside,
        );
        let dot_center = Pos2::new(rect.left() + pad.x + 4.0, rect.center().y);
        if *checked {
            painter.circle_filled(
                dot_center,
                3.5,
                ACCENT.gamma_multiply(if enabled { 1.0 } else { 0.5 }),
            );
        } else {
            painter.circle_filled(
                dot_center,
                3.0,
                lerp_color(
                    SUCCESS.gamma_multiply(0.85),
                    MUTED,
                    if enabled { 0.0 } else { 1.0 },
                ),
            );
        }
        let text_color = if !enabled {
            MUTED
        } else {
            lerp_color(SECONDARY, TEXT, checked_t.max(hover_t * 0.7))
        };
        let text_origin = Pos2::new(
            rect.left() + pad.x + dot_space,
            rect.center().y - galley.rect.center().y,
        );
        painter.galley(text_origin, galley, text_color);
    }
    response
}

/// Visual tone for Studio Craft interactive buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ButtonTone {
    Ghost,
    Soft,
    Primary,
    Amber,
    AmberSolid,
}

/// Measures the exact vertical ink center of capital glyphs (`"H"`) for a given
/// font so mixed-case labels with or without descenders (`g`, `p`, `y`) sit on
/// one uniform optical horizontal axis alongside vector icons.
pub(super) fn cap_center_y(ui: &egui::Ui, font: FontId) -> f32 {
    let ref_galley = ui.fonts(|f| f.layout_no_wrap("H".into(), font, TEXT));
    if ref_galley.mesh_bounds.is_positive() {
        ref_galley.mesh_bounds.center().y
    } else {
        ref_galley.rect.center().y
    }
}

/// Sleek, optically centered popup menu item row (replaces stock cramped menu buttons).
pub(super) fn menu_item(ui: &mut egui::Ui, label: &str) -> egui::Response {
    let font = ui.style().text_styles[&egui::TextStyle::Button].clone();
    let galley = ui.fonts(|f| f.layout_no_wrap(label.to_owned(), font.clone(), TEXT));
    let min_w = (galley.size().x + 24.0).max(168.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(min_w, 29.0), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
    });
    if ui.is_rect_visible(rect) {
        let enabled = ui.is_enabled();
        let hover_t = ui.ctx().animate_bool_with_time(
            response.id.with("mi-h"),
            enabled && (response.hovered() || response.has_focus()),
            0.10,
        );
        if hover_t > 0.01 {
            ui.painter()
                .rect_filled(rect, 6.0, HOVER.gamma_multiply(hover_t * 0.95));
        }
        let fg = if !enabled {
            MUTED.gamma_multiply(0.7)
        } else {
            lerp_color(TEXT.gamma_multiply(0.92), Color32::WHITE, hover_t)
        };
        let cap_cy = cap_center_y(ui, font);
        let ppp = ui.pixels_per_point();
        let origin = Pos2::new(
            ((rect.left() + 10.0) * ppp).round() / ppp,
            ((rect.center().y - cap_cy) * ppp).round() / ppp,
        );
        ui.painter().galley(origin, galley, fg);
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Optically centered Studio Craft button with optional crisp vector icon and
/// smooth event-driven hover interpolation (settles back to 0% idle CPU).
#[allow(clippy::too_many_arguments)]
pub(super) fn studio_button(
    ui: &mut egui::Ui,
    tone: ButtonTone,
    icon: Option<icons::Icon>,
    trailing_icon: Option<icons::Icon>,
    label: &str,
    min_size: Vec2,
    height: f32,
) -> egui::Response {
    let text_style = if height <= 24.0 {
        egui::TextStyle::Small
    } else {
        egui::TextStyle::Button
    };
    let font = ui.style().text_styles[&text_style].clone();
    let galley = if label.is_empty() {
        None
    } else {
        Some(egui::WidgetText::from(label).into_galley(
            ui,
            Some(egui::TextWrapMode::Extend),
            f32::INFINITY,
            text_style,
        ))
    };
    let icon_size = if height <= 24.0 { 11.5 } else { 13.5 };
    let pad_x = if label.is_empty() {
        0.0
    } else if height <= 24.0 {
        9.0
    } else {
        11.0
    };
    let gap = 6.0;
    let text_ink = galley.as_ref().map(|g| {
        if g.mesh_bounds.is_positive() {
            g.mesh_bounds
        } else {
            g.rect
        }
    });
    let text_w = text_ink.map_or(0.0, |r| r.width());
    let mut content_w = text_w;
    if icon.is_some() {
        content_w += icon_size + if galley.is_some() { gap } else { 0.0 };
    }
    if trailing_icon.is_some() {
        content_w += icon_size
            + if galley.is_some() || icon.is_some() {
                gap
            } else {
                0.0
            };
    }
    let width = (content_w + pad_x * 2.0).max(min_size.x).max(height);
    let desired = Vec2::new(width, height.max(min_size.y));
    let (rect, response) = ui.allocate_exact_size(desired, Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
    });
    if ui.is_rect_visible(rect) {
        let enabled = ui.is_enabled();
        let hover_t = ui.ctx().animate_bool_with_time(
            response.id.with("sb-hover"),
            enabled && (response.hovered() || response.has_focus()),
            0.12,
        );
        let press_t = ui.ctx().animate_bool_with_time(
            response.id.with("sb-press"),
            enabled && response.is_pointer_button_down_on(),
            0.07,
        );
        let radius = if height <= 24.0 { 6.5 } else { 7.5 };
        let (fill, border, fg) = match tone {
            ButtonTone::Ghost => (
                lerp_color(Color32::TRANSPARENT, HOVER, hover_t * 0.9),
                lerp_color(
                    Color32::TRANSPARENT,
                    BORDER_STRONG.gamma_multiply(0.55),
                    hover_t,
                ),
                if !enabled {
                    MUTED.gamma_multiply(0.75)
                } else {
                    lerp_color(SECONDARY, TEXT, hover_t)
                },
            ),
            ButtonTone::Soft => (
                lerp_color(SURFACE_SUBTLE, HOVER, hover_t),
                lerp_color(BORDER, BORDER_STRONG, hover_t),
                if !enabled {
                    MUTED.gamma_multiply(0.75)
                } else {
                    lerp_color(TEXT.gamma_multiply(0.92), TEXT, hover_t)
                },
            ),
            ButtonTone::Primary => (
                if !enabled {
                    PRIMARY.gamma_multiply(0.45)
                } else {
                    lerp_color(PRIMARY, PRIMARY_HOVER, hover_t * 0.85)
                },
                if !enabled {
                    PRIMARY.gamma_multiply(0.35)
                } else {
                    lerp_color(
                        Color32::from_rgba_unmultiplied(147, 197, 253, 95),
                        Color32::from_rgba_unmultiplied(191, 219, 254, 150),
                        hover_t,
                    )
                },
                if enabled {
                    Color32::WHITE
                } else {
                    Color32::from_white_alpha(140)
                },
            ),
            ButtonTone::Amber => (
                if !enabled {
                    SURFACE_SUBTLE
                } else {
                    lerp_color(SUGGEST_SURFACE, Color32::from_rgb(58, 42, 18), hover_t)
                },
                if !enabled {
                    BORDER
                } else {
                    lerp_color(
                        SUGGEST.gamma_multiply(0.48),
                        SUGGEST.gamma_multiply(0.88),
                        hover_t,
                    )
                },
                if !enabled {
                    MUTED
                } else {
                    lerp_color(SUGGEST_TEXT, Color32::from_rgb(255, 243, 219), hover_t)
                },
            ),
            ButtonTone::AmberSolid => (
                lerp_color(SUGGEST, Color32::from_rgb(252, 186, 68), hover_t),
                Color32::from_rgba_unmultiplied(255, 232, 186, 110),
                Color32::from_rgb(19, 14, 4),
            ),
        };
        let painter = ui.painter();
        let draw_rect = rect.shrink(press_t * 0.6);
        if matches!(tone, ButtonTone::Primary) && enabled {
            // Subtle vertical cobalt gradient + top specular sheen.
            let top = lerp_color(PRIMARY_TOP, PRIMARY_HOVER, hover_t);
            let bot = lerp_color(PRIMARY, PRIMARY_TOP, hover_t * 0.5);
            painter.rect_filled(draw_rect, radius, bot);
            let top_half = Rect::from_min_max(
                draw_rect.min,
                Pos2::new(draw_rect.right(), draw_rect.center().y),
            );
            painter.rect_filled(
                top_half,
                egui::CornerRadius {
                    nw: radius as u8,
                    ne: radius as u8,
                    sw: 0,
                    se: 0,
                },
                top.gamma_multiply(0.55),
            );
            painter.rect_stroke(
                draw_rect,
                radius,
                Stroke::new(1.0, border),
                egui::StrokeKind::Inside,
            );
            paint_top_specular(painter, draw_rect, radius);
        } else {
            painter.rect(
                draw_rect,
                radius,
                fill,
                Stroke::new(1.0, border),
                egui::StrokeKind::Inside,
            );
        }
        let ppp = ui.pixels_per_point();
        let mut cursor_x = draw_rect.center().x - content_w * 0.5;
        let cy = draw_rect.center().y;
        if let Some(ico) = icon {
            icons::paint(
                painter,
                Pos2::new(cursor_x + icon_size * 0.5, cy),
                icon_size,
                ico,
                fg,
            );
            cursor_x += icon_size + gap;
        }
        if let (Some(galley), Some(ink)) = (galley, text_ink) {
            let cap_cy = cap_center_y(ui, font);
            let origin = Pos2::new(
                ((cursor_x - ink.left()) * ppp).round() / ppp,
                ((cy - cap_cy) * ppp).round() / ppp,
            );
            painter.galley(origin, galley, fg);
            cursor_x += text_w + gap;
        }
        if let Some(ico) = trailing_icon {
            icons::paint(
                painter,
                Pos2::new(cursor_x + icon_size * 0.5, cy),
                icon_size,
                ico,
                fg,
            );
        }
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Compact square icon-only button with smooth hover glow and tooltip.
pub(super) fn icon_button(
    ui: &mut egui::Ui,
    icon: icons::Icon,
    label: &str,
    tone: ButtonTone,
    size: f32,
) -> egui::Response {
    let resp = studio_button(ui, tone, Some(icon), None, "", Vec2::splat(size), size);
    resp.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
    });
    resp.on_hover_text(label)
}

/// Borderless Studio Craft menu trigger button (for `File` and `···`) with
/// smooth hover fill while preserving egui's stock popup behavior.
pub(super) fn ghost_menu_button<R>(
    ui: &mut egui::Ui,
    label: &str,
    icon: Option<icons::Icon>,
    contents: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<Option<R>> {
    let galley = if label.is_empty() {
        None
    } else {
        Some(egui::WidgetText::from(label).into_galley(
            ui,
            Some(egui::TextWrapMode::Extend),
            f32::INFINITY,
            egui::TextStyle::Button,
        ))
    };
    let size = if let Some(g) = &galley {
        Vec2::new(g.size().x + 20.0, 28.0)
    } else {
        Vec2::new(28.0, 28.0)
    };
    let id = ui.next_auto_id().with("ghost-menu");
    let button = egui::Button::new(egui::Atom::custom(
        id,
        size - ui.spacing().button_padding * 2.0,
    ))
    .fill(Color32::TRANSPARENT)
    .stroke(Stroke::NONE)
    .frame(false)
    .min_size(size);
    let menu = egui::containers::menu::MenuButton::from_button(button).ui(ui, contents);
    let response = &menu.0;
    if ui.is_rect_visible(response.rect) {
        let active = response.hovered() || menu.1.is_some();
        let hover_t = ui
            .ctx()
            .animate_bool_with_time(response.id.with("gm"), active, 0.12);
        let fill = lerp_color(Color32::TRANSPARENT, HOVER, hover_t * 0.9);
        let fg = lerp_color(SECONDARY, TEXT, hover_t);
        ui.painter().rect_filled(response.rect, 7.0, fill);
        if let Some(ico) = icon {
            icons::paint(ui.painter(), response.rect.center(), 14.0, ico, fg);
        } else if let Some(galley) = galley {
            let ink = if galley.mesh_bounds.is_positive() {
                galley.mesh_bounds
            } else {
                galley.rect
            };
            let cap_cy = cap_center_y(ui, ui.style().text_styles[&egui::TextStyle::Button].clone());
            let ppp = ui.pixels_per_point();
            let origin = Pos2::new(
                ((response.rect.center().x - ink.center().x) * ppp).round() / ppp,
                ((response.rect.center().y - cap_cy) * ppp).round() / ppp,
            );
            ui.painter().galley(origin, galley, fg);
        }
    }
    egui::InnerResponse::new(menu.1.map(|r| r.inner), menu.0)
}

/// Recessed Studio Craft segmented control with a smoothly gliding active pill.
pub(super) fn segmented_tabs(
    ui: &mut egui::Ui,
    id: egui::Id,
    active: usize,
    labels: &[&str],
) -> (Option<usize>, Vec<Rect>) {
    let count = labels.len().max(1);
    let total_w = ui.available_width().max(120.0);
    let height = 30.0;
    let (outer, _) = ui.allocate_exact_size(Vec2::new(total_w, height), Sense::hover());
    let painter = ui.painter();
    painter.rect(
        outer,
        8.5,
        RAIL,
        Stroke::new(1.0, BORDER),
        egui::StrokeKind::Inside,
    );
    let pad = 3.0;
    let inner = outer.shrink(pad);
    let seg_w = inner.width() / count as f32;

    // Smoothly glide the elevated pill horizontally between tabs.
    let anim_idx = ui
        .ctx()
        .animate_value_with_time(id.with("pill-x"), active as f32, 0.18);
    let pill = Rect::from_min_size(
        Pos2::new(inner.left() + anim_idx * seg_w, inner.top()),
        Vec2::new(seg_w, inner.height()),
    );
    painter.rect(
        pill,
        6.0,
        SURFACE,
        Stroke::new(1.0, BORDER_STRONG.gamma_multiply(0.85)),
        egui::StrokeKind::Inside,
    );
    paint_top_specular(painter, pill, 6.0);

    let mut clicked = None;
    let mut rects = Vec::with_capacity(count);
    let ppp = ui.pixels_per_point();
    for (idx, &label) in labels.iter().enumerate() {
        let cell = Rect::from_min_size(
            Pos2::new(inner.left() + idx as f32 * seg_w, inner.top()),
            Vec2::new(seg_w, inner.height()),
        );
        let resp = ui
            .interact(cell, id.with(("seg", idx)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        resp.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::WidgetType::Button,
                ui.is_enabled(),
                idx == active,
                label,
            )
        });
        if resp.clicked() {
            clicked = Some(idx);
        }
        let is_active = idx == active;
        let hover_t =
            ui.ctx()
                .animate_bool_with_time(id.with(("seg-h", idx)), resp.hovered(), 0.11);
        let color = if is_active {
            TEXT
        } else {
            lerp_color(MUTED, SECONDARY, hover_t)
        };
        let small_font = ui.style().text_styles[&egui::TextStyle::Small].clone();
        let cap_cy = cap_center_y(ui, small_font);
        let galley = egui::WidgetText::from(label).into_galley(
            ui,
            Some(egui::TextWrapMode::Extend),
            f32::INFINITY,
            egui::TextStyle::Small,
        );
        let ink = if galley.mesh_bounds.is_positive() {
            galley.mesh_bounds
        } else {
            galley.rect
        };
        let origin = Pos2::new(
            ((cell.center().x - ink.center().x) * ppp).round() / ppp,
            ((cell.center().y - cap_cy) * ppp).round() / ppp,
        );
        painter.galley(origin, galley, color);
        rects.push(cell);
    }
    (clicked, rects)
}

/// Sleek studio slider without oversized hollow stock egui knobs.
pub(super) fn slim_slider(
    ui: &mut egui::Ui,
    value: &mut f64,
    min: f64,
    max: f64,
    logarithmic: bool,
    width: f32,
    label: &str,
) -> egui::Response {
    let desired = Vec2::new(width.max(48.0), 22.0);
    let (rect, mut response) = ui.allocate_exact_size(desired, Sense::click_and_drag());
    let track_margin = 6.0;
    let track_left = rect.left() + track_margin;
    let track_right = (rect.right() - track_margin).max(track_left + 1.0);
    let track_width = track_right - track_left;

    let to_fraction = |v: f64| -> f32 {
        let clamped = v.clamp(min, max);
        if logarithmic && min > 0.0 && max > min {
            ((clamped.ln() - min.ln()) / (max.ln() - min.ln())) as f32
        } else if max > min {
            ((clamped - min) / (max - min)) as f32
        } else {
            0.0
        }
    };
    let from_fraction = |t: f32| -> f64 {
        let t = f64::from(t.clamp(0.0, 1.0));
        if logarithmic && min > 0.0 && max > min {
            (min.ln() + t * (max.ln() - min.ln())).exp().clamp(min, max)
        } else {
            (min + t * (max - min)).clamp(min, max)
        }
    };

    if ui.is_enabled() {
        if let Some(pos) = response.interact_pointer_pos()
            && (response.clicked() || response.dragged() || response.is_pointer_button_down_on())
        {
            let next = from_fraction((pos.x - track_left) / track_width);
            if (next - *value).abs() > 1e-9 {
                *value = next;
                response.mark_changed();
            }
        }
        if response.has_focus() {
            let step = 0.05_f32;
            let current = to_fraction(*value);
            if ui.input(|i| {
                i.key_pressed(egui::Key::ArrowRight) || i.key_pressed(egui::Key::ArrowUp)
            }) {
                *value = from_fraction(current + step);
                response.mark_changed();
            }
            if ui.input(|i| {
                i.key_pressed(egui::Key::ArrowLeft) || i.key_pressed(egui::Key::ArrowDown)
            }) {
                *value = from_fraction(current - step);
                response.mark_changed();
            }
        }
    }

    response.widget_info(|| egui::WidgetInfo::slider(ui.is_enabled(), *value, label));

    if ui.is_rect_visible(rect) {
        let enabled = ui.is_enabled();
        let active = enabled && (response.hovered() || response.dragged() || response.has_focus());
        let active_t = ui
            .ctx()
            .animate_bool_with_time(response.id.with("sl-act"), active, 0.13);
        let drag_t = ui.ctx().animate_bool_with_time(
            response.id.with("sl-drag"),
            enabled && response.dragged(),
            0.08,
        );
        let frac = to_fraction(*value);
        let thumb_x = track_left + frac * track_width;
        let cy = rect.center().y;
        let track_h = 3.0 + 1.5 * active_t;
        let painter = ui.painter();
        let full_track = Rect::from_min_max(
            Pos2::new(track_left, cy - track_h * 0.5),
            Pos2::new(track_right, cy + track_h * 0.5),
        );
        painter.rect_filled(
            full_track,
            track_h * 0.5,
            BORDER_STRONG.gamma_multiply(0.85),
        );
        let filled_track = Rect::from_min_max(
            Pos2::new(track_left, cy - track_h * 0.5),
            Pos2::new(thumb_x.max(track_left), cy + track_h * 0.5),
        );
        painter.rect_filled(
            filled_track,
            track_h * 0.5,
            if enabled {
                lerp_color(ACCENT, ACCENT_SOFT, active_t)
            } else {
                MUTED
            },
        );
        let radius = 4.0 + 1.6 * active_t + 0.6 * drag_t;
        if active_t > 0.01 && enabled {
            painter.circle_filled(
                Pos2::new(thumb_x, cy),
                radius + 3.5 * active_t,
                ACCENT.gamma_multiply(0.24 * active_t),
            );
        }
        painter.circle_filled(
            Pos2::new(thumb_x, cy),
            radius,
            if enabled { Color32::WHITE } else { MUTED },
        );
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Subtle horizontal hairline divider for inspector and panel chrome.
pub(super) fn hairline(ui: &mut egui::Ui) {
    let available = ui.available_width().max(1.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(available, 9.0), Sense::hover());
    if ui.is_rect_visible(rect) {
        let y = rect.center().y;
        ui.painter().line_segment(
            [Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)],
            Stroke::new(1.0, BORDER),
        );
    }
}

pub(super) enum TransportIcon {
    Play,
    Pause,
    Previous,
    Next,
}
pub(super) fn transport_button(
    ui: &mut egui::Ui,
    icon: TransportIcon,
    label: &str,
) -> egui::Response {
    let is_play = matches!(icon, TransportIcon::Play | TransportIcon::Pause);
    let size = if is_play {
        Vec2::splat(34.0)
    } else {
        Vec2::splat(28.0)
    };
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let response = response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(label);
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
    });
    if ui.is_rect_visible(rect) {
        let enabled = ui.is_enabled();
        let hover_t = ui.ctx().animate_bool_with_time(
            response.id.with("tr-h"),
            enabled && (response.hovered() || response.has_focus()),
            0.12,
        );
        let press_t = ui.ctx().animate_bool_with_time(
            response.id.with("tr-p"),
            enabled && response.is_pointer_button_down_on(),
            0.07,
        );
        let center = rect.center();
        let painter = ui.painter();
        let glyph_color = if is_play {
            let r = 16.0 + 1.0 * hover_t - 0.8 * press_t;
            if hover_t > 0.01 && enabled {
                painter.circle_filled(
                    center,
                    r + 3.0 * hover_t,
                    Color32::from_white_alpha((32.0 * hover_t) as u8),
                );
            }
            painter.circle_filled(
                center,
                r,
                if enabled {
                    lerp_color(Color32::from_rgb(240, 243, 248), Color32::WHITE, hover_t)
                } else {
                    SURFACE
                },
            );
            if enabled {
                Color32::from_rgb(10, 12, 17)
            } else {
                MUTED
            }
        } else {
            if hover_t > 0.01 {
                painter.rect_filled(rect, 7.0, HOVER.gamma_multiply(hover_t * 0.9));
            }
            if enabled {
                lerp_color(SECONDARY, TEXT, hover_t)
            } else {
                MUTED
            }
        };
        match icon {
            TransportIcon::Play => {
                painter.add(egui::Shape::convex_polygon(
                    vec![
                        center + Vec2::new(-3.5, -6.0),
                        center + Vec2::new(6.0, 0.0),
                        center + Vec2::new(-3.5, 6.0),
                    ],
                    glyph_color,
                    Stroke::NONE,
                ));
            }
            TransportIcon::Pause => {
                for x in [-4.5, 1.5] {
                    painter.rect_filled(
                        Rect::from_min_size(center + Vec2::new(x, -6.0), Vec2::new(3.0, 12.0)),
                        1.0,
                        glyph_color,
                    );
                }
            }
            TransportIcon::Previous | TransportIcon::Next => {
                let direction = if matches!(icon, TransportIcon::Previous) {
                    -1.0
                } else {
                    1.0
                };
                painter.line_segment(
                    [
                        center + Vec2::new(direction * 5.5, -5.0),
                        center + Vec2::new(direction * 5.5, 5.0),
                    ],
                    Stroke::new(1.6, glyph_color),
                );
                painter.add(egui::Shape::convex_polygon(
                    vec![
                        center + Vec2::new(-direction * 4.8, -5.0),
                        center + Vec2::new(direction * 3.0, 0.0),
                        center + Vec2::new(-direction * 4.8, 5.0),
                    ],
                    glyph_color,
                    Stroke::NONE,
                ));
            }
        }
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn action_rows_paint_labels_on_a_shared_baseline() {
        for fallback in [false, true] {
            let ctx = egui::Context::default();
            configure(&ctx);
            if fallback {
                ctx.set_fonts(egui::FontDefinitions::default());
                ctx.style_mut(|s| {
                    s.text_styles
                        .insert(egui::TextStyle::Heading, FontId::proportional(15.0));
                });
            }
            for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
                for timeline in [false, true] {
                    for enabled in [false, true] {
                        let mut input = egui::RawInput {
                            screen_rect: Some(Rect::from_min_size(
                                Pos2::ZERO,
                                Vec2::new(900.0, 200.0),
                            )),
                            ..Default::default()
                        };
                        input
                            .viewports
                            .get_mut(&egui::ViewportId::ROOT)
                            .unwrap()
                            .native_pixels_per_point = Some(scale);
                        let mut buttons = Vec::new();
                        let mut spinner = Rect::NOTHING;
                        let output = ctx.run(input, |ctx| {
                            egui::CentralPanel::default().show(ctx, |ui| {
                                action_row(ui, |ui| {
                                    if timeline {
                                        ui.heading("Timeline");
                                        ui.separator();
                                        for label in
                                            ["Undo", "Redo", "Split", "Delete", "Suggest highlight"]
                                        {
                                            buttons.push((
                                                label,
                                                ui.add_enabled(enabled, row_button(label)).rect,
                                            ));
                                        }
                                    } else {
                                        spinner = ui.spinner().rect;
                                        ui.label("Exporting…");
                                        buttons.push((
                                            "Cancel",
                                            ui.add_enabled(enabled, row_button("Cancel")).rect,
                                        ));
                                    }
                                });
                            });
                        });
                        let text = |label: &str| {
                            output
                                .shapes
                                .iter()
                                .find_map(|s| match &s.shape {
                                    egui::Shape::Text(text) if text.galley.text() == label => {
                                        Some(text)
                                    }
                                    _ => None,
                                })
                                .expect("Missing painted row label")
                        };
                        // Inspect the actual painted glyph baseline, including the
                        // galley row offset, rather than comparing widget boxes.
                        let baseline = |label: &str| {
                            let text = text(label);
                            let row = &text.galley.rows[0];
                            // epaint snaps each TextShape origin during tessellation.
                            (text.pos.y * scale).round() / scale + row.pos.y + row.glyphs[0].pos.y
                        };
                        let reference = baseline(if timeline { "Undo" } else { "Exporting…" });
                        for (label, rect) in &buttons {
                            let delta = (baseline(label) - reference) * scale;
                            assert!(
                                delta.abs() <= 0.51,
                                "{label} baseline drifts {delta} pixels: scale={scale}, fallback={fallback}, enabled={enabled}"
                            );
                            let text = text(label);
                            assert!(rect.contains_rect(
                                text.galley.mesh_bounds.translate(text.pos.to_vec2())
                            ));
                            let center = text.pos.x + text.galley.mesh_bounds.center().x;
                            assert!(((center - rect.center().x) * scale).abs() <= 0.51);
                        }
                        if !timeline {
                            assert!(
                                ((spinner.center().y - buttons[0].1.center().y) * scale).abs()
                                    <= 0.51,
                                "Spinner and Cancel must share the final row center"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn action_labels_center_visible_glyphs_at_each_scale_and_state() {
        for fallback in [false, true] {
            let ctx = egui::Context::default();
            configure(&ctx);
            ctx.enable_accesskit();
            if fallback {
                ctx.set_fonts(egui::FontDefinitions::default());
                ctx.style_mut(|s| {
                    s.text_styles
                        .insert(egui::TextStyle::Heading, FontId::proportional(15.0));
                });
            }
            for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
                for layout in [
                    egui::Layout::left_to_right(egui::Align::Center),
                    egui::Layout::right_to_left(egui::Align::Center),
                    egui::Layout::top_down(egui::Align::Min),
                ] {
                    for label in [
                        "+ Import",
                        "Export",
                        "Save",
                        "Reset",
                        "Trim before",
                        "Accept",
                        "Dismiss",
                        "×",
                        "Ångström",
                        "File",
                        "…",
                    ] {
                        for size in [Vec2::ZERO, Vec2::new(140.0, 40.0)] {
                            if matches!(label, "File" | "…") && size != Vec2::ZERO {
                                continue;
                            }
                            for state in ["rest", "hover", "press", "focus", "disabled"] {
                                let input = |events| {
                                    let mut input = egui::RawInput {
                                        screen_rect: Some(Rect::from_min_size(
                                            Pos2::ZERO,
                                            Vec2::new(640.0, 480.0),
                                        )),
                                        events,
                                        ..Default::default()
                                    };
                                    input
                                        .viewports
                                        .get_mut(&egui::ViewportId::ROOT)
                                        .unwrap()
                                        .native_pixels_per_point = Some(scale);
                                    input
                                };
                                let draw = |ctx: &egui::Context| {
                                    egui::CentralPanel::default()
                                        .show(ctx, |ui| {
                                            ui.with_layout(layout, |ui| {
                                                if matches!(label, "File" | "…") {
                                                    return ui
                                                        .add_enabled_ui(state != "disabled", |ui| {
                                                            menu_button(ui, label, |ui| {
                                                                ui.label("Menu item");
                                                            })
                                                            .response
                                                        })
                                                        .inner;
                                                }
                                                let mut action = button(label).min_size(size);
                                                if label == "+ Import" {
                                                    action =
                                                        action.stroke(Stroke::new(1.0, BORDER));
                                                }
                                                if label == "Export" {
                                                    action = action.fill(PRIMARY);
                                                }
                                                ui.add_enabled(state != "disabled", action)
                                            })
                                            .inner
                                        })
                                        .inner
                                };
                                egui::Popup::close_all(&ctx);
                                let mut response = None;
                                let _ = ctx.run(
                                    input(vec![
                                        egui::Event::PointerButton {
                                            pos: Pos2::ZERO,
                                            button: egui::PointerButton::Primary,
                                            pressed: false,
                                            modifiers: Default::default(),
                                        },
                                        egui::Event::PointerGone,
                                    ]),
                                    |ctx| {
                                        response = Some(draw(ctx));
                                    },
                                );
                                let response = response.unwrap();
                                ctx.memory_mut(|m| {
                                    m.surrender_focus(response.id);
                                    if state == "focus" {
                                        m.request_focus(response.id);
                                    }
                                });
                                let mut events = Vec::new();
                                if state == "hover" || state == "press" {
                                    events.push(egui::Event::PointerMoved(response.rect.center()));
                                }
                                if state == "press" {
                                    events.push(egui::Event::PointerButton {
                                        pos: response.rect.center(),
                                        button: egui::PointerButton::Primary,
                                        pressed: true,
                                        modifiers: Default::default(),
                                    });
                                }
                                let mut rect = Rect::NOTHING;
                                let output = ctx.run(input(events), |ctx| {
                                    let response = draw(ctx);
                                    match state {
                                        "hover" => assert!(response.hovered()),
                                        "press" => assert!(response.is_pointer_button_down_on()),
                                        "focus" => assert!(response.has_focus()),
                                        "disabled" => assert!(!response.enabled()),
                                        _ => {}
                                    }
                                    rect = response.rect;
                                });
                                assert!((ctx.pixels_per_point() - scale).abs() < 0.001);
                                let text = output
                                    .shapes
                                    .iter()
                                    .find_map(|s| match &s.shape {
                                        egui::Shape::Text(text) if text.galley.text() == label => {
                                            Some(text)
                                        }
                                        _ => None,
                                    })
                                    .expect("Missing painted action label");
                                let center = text.pos + text.galley.mesh_bounds.center().to_vec2();
                                let delta = (center - rect.center()) * scale;
                                assert!(
                                    delta.x.abs() <= 0.51 && delta.y.abs() <= 0.51,
                                    "Visible label {label} drifts {delta:?} pixels at scale {scale}, {state}, fallback={fallback}, {layout:?}"
                                );
                                assert!(
                                    rect.contains_rect(
                                        text.galley.mesh_bounds.translate(text.pos.to_vec2())
                                    ),
                                    "Action glyphs escape the button"
                                );
                                let tree = output.platform_output.accesskit_update.unwrap();
                                assert!(
                                    tree.nodes.iter().any(|(_, node)| node.role()
                                        == egui::accesskit::Role::Button
                                        && node.label() == Some(label))
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    fn luminance(color: Color32) -> f64 {
        let linear = |value: u8| {
            let v = f64::from(value) / 255.0;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(color.r()) + 0.7152 * linear(color.g()) + 0.0722 * linear(color.b())
    }
    #[test]
    fn normal_text_and_export_label_have_readable_contrast() {
        for (foreground, background) in [
            (TEXT, PANEL),
            (SECONDARY, PANEL),
            (SECONDARY, SURFACE),
            (TEXT, SELECTED),
            (TEXT, SUGGEST_SURFACE),
            (SUGGEST, PANEL),
            (Color32::WHITE, PRIMARY),
        ] {
            let (a, b) = (luminance(foreground), luminance(background));
            assert!(
                (a.max(b) + 0.05) / (a.min(b) + 0.05) >= 4.5,
                "Insufficient text contrast: {foreground:?} on {background:?}"
            );
        }
    }
}
