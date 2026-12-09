use eframe::egui::{self, Color32, Pos2, Rect, Shape, Stroke};

/// Crisp geometric vector icons painted directly with `egui::Painter`.
/// Keeps the binary self-contained with zero external icon fonts or assets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Icon {
    Sidebar,
    Save,
    More,
    Export,
    Plus,
    Search,
    Undo,
    Redo,
    Scissors,
    Trash,
    Sparkle,
    ZoomOut,
    ZoomIn,
    TrimBefore,
    TrimAfter,
    Waveform,
    VolumeHigh,
    VolumeLow,
    VolumeMuted,
    Folder,
    Link,
    Copy,
    Check,
    Close,
    Film,
    External,
}

pub(super) fn paint(painter: &egui::Painter, center: Pos2, size: f32, icon: Icon, color: Color32) {
    let s = size * 0.5;
    let sw = (size * 0.115).clamp(1.35, 2.0);
    let stroke = Stroke::new(sw, color);
    let pt = |x: f32, y: f32| Pos2::new(center.x + x * s, center.y + y * s);

    match icon {
        Icon::Sidebar => {
            let r = Rect::from_min_max(pt(-0.82, -0.70), pt(0.82, 0.70));
            painter.rect_stroke(r, size * 0.16, stroke, egui::StrokeKind::Middle);
            painter.line_segment([pt(-0.24, -0.68), pt(-0.24, 0.68)], stroke);
        }
        Icon::Save => {
            let r = Rect::from_min_max(pt(-0.72, -0.75), pt(0.72, 0.75));
            painter.rect_stroke(r, size * 0.12, stroke, egui::StrokeKind::Middle);
            painter.rect_stroke(
                Rect::from_min_max(pt(-0.38, -0.74), pt(0.28, -0.18)),
                1.0,
                stroke,
                egui::StrokeKind::Middle,
            );
            painter.rect_stroke(
                Rect::from_min_max(pt(-0.42, 0.18), pt(0.42, 0.74)),
                1.0,
                stroke,
                egui::StrokeKind::Middle,
            );
        }
        Icon::More => {
            let r = (size * 0.095).max(1.25);
            for dx in [-0.55, 0.0, 0.55] {
                painter.circle_filled(pt(dx, 0.0), r, color);
            }
        }
        Icon::Export => {
            painter.line_segment([pt(-0.48, 0.48), pt(0.48, -0.48)], stroke);
            painter.line_segment([pt(-0.12, -0.48), pt(0.48, -0.48)], stroke);
            painter.line_segment([pt(0.48, -0.48), pt(0.48, 0.12)], stroke);
        }
        Icon::Plus => {
            painter.line_segment([pt(0.0, -0.62), pt(0.0, 0.62)], stroke);
            painter.line_segment([pt(-0.62, 0.0), pt(0.62, 0.0)], stroke);
        }
        Icon::Search => {
            painter.circle_stroke(pt(-0.14, -0.14), s * 0.54, stroke);
            painter.line_segment([pt(0.26, 0.26), pt(0.74, 0.74)], stroke);
        }
        Icon::Undo => {
            let pts = [
                pt(-0.56, -0.18),
                pt(0.22, -0.18),
                pt(0.56, -0.02),
                pt(0.66, 0.26),
                pt(0.52, 0.54),
                pt(0.18, 0.64),
                pt(-0.18, 0.64),
            ];
            painter.add(Shape::line(pts.to_vec(), stroke));
            painter.line_segment([pt(-0.22, -0.54), pt(-0.60, -0.18)], stroke);
            painter.line_segment([pt(-0.22, 0.18), pt(-0.60, -0.18)], stroke);
        }
        Icon::Redo => {
            let pts = [
                pt(0.56, -0.18),
                pt(-0.22, -0.18),
                pt(-0.56, -0.02),
                pt(-0.66, 0.26),
                pt(-0.52, 0.54),
                pt(-0.18, 0.64),
                pt(0.18, 0.64),
            ];
            painter.add(Shape::line(pts.to_vec(), stroke));
            painter.line_segment([pt(0.22, -0.54), pt(0.60, -0.18)], stroke);
            painter.line_segment([pt(0.22, 0.18), pt(0.60, -0.18)], stroke);
        }
        Icon::Scissors => {
            painter.circle_stroke(pt(-0.46, -0.44), s * 0.27, stroke);
            painter.circle_stroke(pt(-0.46, 0.44), s * 0.27, stroke);
            painter.line_segment([pt(-0.22, -0.26), pt(0.68, 0.46)], stroke);
            painter.line_segment([pt(-0.22, 0.26), pt(0.68, -0.46)], stroke);
        }
        Icon::Trash => {
            painter.line_segment([pt(-0.68, -0.46), pt(0.68, -0.46)], stroke);
            painter.line_segment([pt(-0.26, -0.46), pt(-0.26, -0.72)], stroke);
            painter.line_segment([pt(-0.26, -0.72), pt(0.26, -0.72)], stroke);
            painter.line_segment([pt(0.26, -0.72), pt(0.26, -0.46)], stroke);
            let body = [
                pt(-0.50, -0.44),
                pt(-0.40, 0.70),
                pt(0.40, 0.70),
                pt(0.50, -0.44),
            ];
            painter.add(Shape::line(body.to_vec(), stroke));
            painter.line_segment([pt(-0.16, -0.16), pt(-0.14, 0.42)], stroke);
            painter.line_segment([pt(0.16, -0.16), pt(0.14, 0.42)], stroke);
        }
        Icon::Sparkle => {
            // Crisp 4-point star for highlight suggestions.
            let pts = vec![
                pt(0.0, -0.84),
                pt(0.22, -0.22),
                pt(0.84, 0.0),
                pt(0.22, 0.22),
                pt(0.0, 0.84),
                pt(-0.22, 0.22),
                pt(-0.84, 0.0),
                pt(-0.22, -0.22),
            ];
            painter.add(Shape::closed_line(pts, stroke));
            painter.circle_filled(pt(0.0, 0.0), s * 0.22, color);
        }
        Icon::ZoomOut => {
            painter.line_segment([pt(-0.55, 0.0), pt(0.55, 0.0)], stroke);
        }
        Icon::ZoomIn => {
            painter.line_segment([pt(-0.55, 0.0), pt(0.55, 0.0)], stroke);
            painter.line_segment([pt(0.0, -0.55), pt(0.0, 0.55)], stroke);
        }
        Icon::TrimBefore => {
            painter.line_segment([pt(-0.64, -0.62), pt(-0.64, 0.62)], stroke);
            painter.line_segment([pt(0.66, 0.0), pt(-0.22, 0.0)], stroke);
            painter.line_segment([pt(0.14, -0.36), pt(-0.22, 0.0)], stroke);
            painter.line_segment([pt(0.14, 0.36), pt(-0.22, 0.0)], stroke);
        }
        Icon::TrimAfter => {
            painter.line_segment([pt(0.64, -0.62), pt(0.64, 0.62)], stroke);
            painter.line_segment([pt(-0.66, 0.0), pt(0.22, 0.0)], stroke);
            painter.line_segment([pt(-0.14, -0.36), pt(0.22, 0.0)], stroke);
            painter.line_segment([pt(-0.14, 0.36), pt(0.22, 0.0)], stroke);
        }
        Icon::Waveform => {
            let bars = [
                (-0.64, 0.24),
                (-0.32, 0.58),
                (0.0, 0.82),
                (0.32, 0.52),
                (0.64, 0.28),
            ];
            for (x, h) in bars {
                painter.line_segment([pt(x, -h), pt(x, h)], stroke);
            }
        }
        Icon::VolumeHigh | Icon::VolumeLow | Icon::VolumeMuted => {
            // Solid speaker cone on left.
            let cone = vec![
                pt(-0.78, -0.26),
                pt(-0.40, -0.26),
                pt(0.02, -0.66),
                pt(0.02, 0.66),
                pt(-0.40, 0.26),
                pt(-0.78, 0.26),
            ];
            painter.add(Shape::convex_polygon(cone, color, Stroke::NONE));
            match icon {
                Icon::VolumeMuted => {
                    painter.line_segment([pt(0.28, -0.28), pt(0.76, 0.28)], stroke);
                    painter.line_segment([pt(0.76, -0.28), pt(0.28, 0.28)], stroke);
                }
                Icon::VolumeLow => {
                    let arc = [pt(0.30, -0.34), pt(0.46, 0.0), pt(0.30, 0.34)];
                    painter.add(Shape::line(arc.to_vec(), stroke));
                }
                Icon::VolumeHigh => {
                    let arc1 = [pt(0.28, -0.32), pt(0.44, 0.0), pt(0.28, 0.32)];
                    let arc2 = [pt(0.54, -0.56), pt(0.76, 0.0), pt(0.54, 0.56)];
                    painter.add(Shape::line(arc1.to_vec(), stroke));
                    painter.add(Shape::line(arc2.to_vec(), stroke));
                }
                _ => {}
            }
        }
        Icon::Folder => {
            let path = [
                pt(-0.76, -0.54),
                pt(-0.18, -0.54),
                pt(0.02, -0.32),
                pt(0.76, -0.32),
                pt(0.76, 0.62),
                pt(-0.76, 0.62),
            ];
            painter.add(Shape::closed_line(path.to_vec(), stroke));
        }
        Icon::Link => {
            painter.line_segment([pt(-0.24, 0.24), pt(0.24, -0.24)], stroke);
            let top = [
                pt(-0.08, -0.44),
                pt(0.24, -0.76),
                pt(0.76, -0.24),
                pt(0.44, 0.08),
            ];
            let bot = [
                pt(0.08, 0.44),
                pt(-0.24, 0.76),
                pt(-0.76, 0.24),
                pt(-0.44, -0.08),
            ];
            painter.add(Shape::line(top.to_vec(), stroke));
            painter.add(Shape::line(bot.to_vec(), stroke));
        }
        Icon::Copy => {
            let back = Rect::from_min_max(pt(-0.68, -0.68), pt(0.22, 0.22));
            let front = Rect::from_min_max(pt(-0.22, -0.22), pt(0.68, 0.68));
            painter.rect_stroke(front, 2.0, stroke, egui::StrokeKind::Middle);
            let back_pts = [
                Pos2::new(back.left(), back.bottom()),
                back.min,
                Pos2::new(back.right(), back.top()),
            ];
            painter.add(Shape::line(back_pts.to_vec(), stroke));
        }
        Icon::Check => {
            let pts = [pt(-0.56, 0.04), pt(-0.16, 0.46), pt(0.62, -0.44)];
            painter.add(Shape::line(pts.to_vec(), stroke));
        }
        Icon::Close => {
            painter.line_segment([pt(-0.46, -0.46), pt(0.46, 0.46)], stroke);
            painter.line_segment([pt(0.46, -0.46), pt(-0.46, 0.46)], stroke);
        }
        Icon::Film => {
            let r = Rect::from_min_max(pt(-0.74, -0.62), pt(0.74, 0.62));
            painter.rect_stroke(r, 2.0, stroke, egui::StrokeKind::Middle);
            painter.line_segment([pt(-0.34, -0.60), pt(-0.34, 0.60)], stroke);
            painter.line_segment([pt(0.34, -0.60), pt(0.34, 0.60)], stroke);
            painter.line_segment([pt(-0.72, 0.0), pt(-0.36, 0.0)], stroke);
            painter.line_segment([pt(0.36, 0.0), pt(0.72, 0.0)], stroke);
        }
        Icon::External => {
            let box_pts = [
                pt(0.10, -0.62),
                pt(-0.62, -0.62),
                pt(-0.62, 0.62),
                pt(0.62, 0.62),
                pt(0.62, -0.10),
            ];
            painter.add(Shape::line(box_pts.to_vec(), stroke));
            painter.line_segment([pt(-0.08, 0.08), pt(0.66, -0.66)], stroke);
            painter.line_segment([pt(0.20, -0.66), pt(0.66, -0.66)], stroke);
            painter.line_segment([pt(0.66, -0.66), pt(0.66, -0.20)], stroke);
        }
    }
}
