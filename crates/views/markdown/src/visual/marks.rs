//! То, что рисуется вокруг строки: фон кода, черта, полосы цитат и знаки
//! пунктов.

use egui::{Align2, FontId, Pos2, Rect, Stroke, Ui, vec2};
use ro_view_kit::Colors;

use crate::editor::Metrics;
use crate::row::{Backdrop, Label, Row, label_area};

/// Высота первой строки вёрстки: по ней стоит знак пункта.
pub(crate) fn first_height(row: &Row) -> f32 {
    let first = row.galley.rows.first();
    first.map_or(row.galley.size().y, |first| first.rect().height())
}

/// Фон кода, черта, полосы цитат и знаки пунктов.
pub(crate) fn backdrop(ui: &Ui, row: &Row, at: Pos2, metrics: Metrics, colors: &Colors) {
    let painter = ui.painter();
    let height = row.galley.size().y;
    let area = Rect::from_min_size(at, vec2(metrics.width, height));
    match row.backdrop {
        Backdrop::None => {}
        Backdrop::Code => {
            painter.rect_filled(area, 0.0, colors.panel);
        }
        Backdrop::Rule => {
            let line = Stroke::new(1.0, colors.border);
            painter.hline(area.x_range(), area.center().y, line);
        }
    }
    for bar in &row.bars {
        let bar = Rect::from_min_size(at + vec2(*bar, 0.0), vec2(3.0, height));
        painter.rect_filled(bar, 1.0, colors.border);
    }
    labels(ui, &row.labels, at, first_height(row), metrics, colors);
}

/// Знаки пунктов слева от строки высотой `first`.
pub(crate) fn labels(
    ui: &Ui,
    labels: &[(f32, Label)],
    at: Pos2,
    first: f32,
    metrics: Metrics,
    colors: &Colors,
) {
    let painter = ui.painter();
    for (right, label) in labels {
        match label {
            Label::Bullet => {
                let center = at + vec2(right - metrics.font * 0.35, first / 2.0);
                painter.circle_filled(center, metrics.font * 0.16, colors.weak);
            }
            Label::Text(text) => {
                let font = FontId::proportional(metrics.font);
                let place = at + vec2(*right, first / 2.0);
                painter.text(place, Align2::RIGHT_CENTER, text, font, colors.weak);
            }
            Label::Task(done, _) => {
                let side = 16.0 * metrics.zoom.min(1.5);
                let area = label_area(*right, first, side).translate(at.to_vec2());
                let area = area.shrink(side * 0.1);
                let line = Stroke::new(1.0, colors.weak);
                painter.rect_stroke(area, 2.0, line, egui::StrokeKind::Inside);
                if *done {
                    let point =
                        |x: f32, y: f32| area.min + vec2(area.width() * x, area.height() * y);
                    let line = Stroke::new(1.5 * metrics.zoom.min(1.5), colors.accent);
                    painter.line_segment([point(0.22, 0.52), point(0.43, 0.74)], line);
                    painter.line_segment([point(0.43, 0.74), point(0.8, 0.28)], line);
                }
            }
        }
    }
}
