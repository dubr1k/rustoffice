//! Линии границ ячеек.

use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, pos2, vec2};
use ro_sheets::{BorderLine, CellBorder, CellBorders};
use ro_view_kit::{Kit, rgb};

use crate::text::readable;

pub(crate) fn paint(
    painter: &Painter,
    rect: Rect,
    borders: CellBorders,
    kit: &Kit,
    screen_corner: Option<Pos2>,
) {
    let mut min = rect.min - vec2(0.5, 0.5);
    let max = rect.max - vec2(0.5, 0.5);
    // У заголовков нет соседней ячейки, на которую могла бы зайти линия.
    // При прокрутке не переносим за край частично скрытой ячейки её рамку.
    if let Some(corner) = screen_corner {
        if rect.left() == corner.x
            && let Some(left) = borders[0]
        {
            min.x = corner.x + pattern(left.line).0 / 2.;
        }
        if rect.top() == corner.y
            && let Some(top) = borders[2]
        {
            min.y = corner.y + pattern(top.line).0 / 2.;
        }
    }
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
    if border.line == BorderLine::Double {
        let across = (ends[1] - ends[0]).normalized().rot90();
        for shift in [-1.0, 1.0] {
            let ends = ends.map(|end| end + across * shift);
            painter.line_segment(ends, Stroke::new(1.0, color));
        }
        return;
    }
    let (width, dashes, gaps) = pattern(border.line);
    let stroke = Stroke::new(width, color);
    if dashes.is_empty() {
        painter.line_segment(ends, stroke);
    } else {
        let shapes = Shape::dashed_line_with_offset(&ends, stroke, dashes, gaps, 0.0);
        painter.extend(shapes);
    }
}

/// Полная ширина линии, длины штрихов и промежутков.
fn pattern(line: BorderLine) -> (f32, &'static [f32], &'static [f32]) {
    match line {
        BorderLine::Thin => (1.0, &[], &[]),
        BorderLine::Medium => (2.0, &[], &[]),
        BorderLine::Thick | BorderLine::Double => (3.0, &[], &[]),
        BorderLine::Hair => (1.0, &[1.0], &[1.0]),
        BorderLine::Dotted => (1.0, &[1.5], &[2.0]),
        BorderLine::Dashed => (1.0, &[4.0], &[2.0]),
        BorderLine::DashDot => (1.0, &[6.0, 2.0], &[2.0, 2.0]),
        BorderLine::DashDotDot => (1.0, &[6.0, 2.0, 2.0], &[2.0, 2.0, 2.0]),
        BorderLine::MediumDashed => (2.0, &[6.0], &[3.0]),
        BorderLine::MediumDashDot | BorderLine::SlantDashDot => (2.0, &[8.0, 3.0], &[3.0, 3.0]),
        BorderLine::MediumDashDotDot => (2.0, &[8.0, 3.0, 3.0], &[3.0, 3.0, 3.0]),
    }
}

#[test]
fn first_cell_keeps_both_strokes_inside_the_pane() {
    let kit = Kit::new(ro_i18n::Language::Russian);
    let ctx = egui::Context::default();
    let clip = Rect::from_min_size(pos2(40., 24.), vec2(400., 200.));
    for line in [
        BorderLine::Thin,
        BorderLine::Medium,
        BorderLine::Thick,
        BorderLine::Double,
    ] {
        let border = Some(CellBorder { line, color: None });
        let cell = Rect::from_min_size(clip.min, vec2(64., 20.));
        let mut frame = ctx.run_ui(Default::default(), |ui| {
            paint(
                &ui.painter_at(clip),
                cell,
                [border, None, border, None],
                &kit,
                Some(clip.min),
            );
        });
        frame.textures_delta.clear();
        let mut count = 0;
        for shape in frame.shapes {
            if let Shape::LineSegment {
                points: [a, b],
                stroke,
            } = shape.shape
            {
                let offset = if a.x == b.x {
                    a.x - clip.left()
                } else {
                    a.y - clip.top()
                };
                assert!(
                    offset >= stroke.width / 2. && offset <= 2.5,
                    "{line:?} {a:?} {b:?}"
                );
                count += 1;
            }
        }
        assert_eq!(count, if line == BorderLine::Double { 4 } else { 2 });
    }
}
