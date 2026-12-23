//! Линии границ ячеек.

use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, pos2, vec2};
use ro_sheets::{BorderLine, CellBorder, CellBorders};
use ro_view_kit::{Kit, rgb};

use crate::text::readable;

pub(crate) fn paint(painter: &Painter, rect: Rect, borders: CellBorders, kit: &Kit) {
    let rect = rect.translate(vec2(-0.5, -0.5));
    let (min, max) = (rect.min, rect.max);
    let ends = [
        [min, pos2(min.x, max.y)],
        [pos2(max.x, min.y), max],
        [min, pos2(max.x, min.y)],
        [pos2(min.x, max.y), max],
    ];
    for (border, ends) in borders.into_iter().zip(ends) {
        if let Some(border) = border {
            line(painter, ends, border, kit);
        }
    }
}

/// Образец линии: он же нужен в списке видов на панели.
pub fn line(painter: &Painter, ends: [Pos2; 2], border: CellBorder, kit: &Kit) {
    let color: Color32 = match border.color.filter(|color| *color != [0, 0, 0]) {
        Some(color) => readable(rgb(color), kit.colors.surface),
        None => kit.colors.text,
    };
    // Длины штрихов и промежутков между ними.
    let (width, dashes, gaps): (f32, &[f32], &[f32]) = match border.line {
        BorderLine::Thin => (1.0, &[], &[]),
        BorderLine::Medium => (2.0, &[], &[]),
        BorderLine::Thick => (3.0, &[], &[]),
        BorderLine::Double => {
            let across = (ends[1] - ends[0]).normalized().rot90();
            for shift in [-1.0, 1.0] {
                let ends = ends.map(|end| end + across * shift);
                painter.line_segment(ends, Stroke::new(1.0, color));
            }
            return;
        }
        BorderLine::Hair => (1.0, &[1.0], &[1.0]),
        BorderLine::Dotted => (1.0, &[1.5], &[2.0]),
        BorderLine::Dashed => (1.0, &[4.0], &[2.0]),
        BorderLine::DashDot => (1.0, &[6.0, 2.0], &[2.0, 2.0]),
        BorderLine::DashDotDot => (1.0, &[6.0, 2.0, 2.0], &[2.0, 2.0, 2.0]),
        BorderLine::MediumDashed => (2.0, &[6.0], &[3.0]),
        BorderLine::MediumDashDot | BorderLine::SlantDashDot => (2.0, &[8.0, 3.0], &[3.0, 3.0]),
        BorderLine::MediumDashDotDot => (2.0, &[8.0, 3.0, 3.0], &[3.0, 3.0, 3.0]),
    };
    let stroke = Stroke::new(width, color);
    if dashes.is_empty() {
        painter.line_segment(ends, stroke);
    } else {
        let shapes = Shape::dashed_line_with_offset(&ends, stroke, dashes, gaps, 0.0);
        painter.extend(shapes);
    }
}
