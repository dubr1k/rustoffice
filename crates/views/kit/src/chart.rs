use egui::epaint::{PathShape, TextShape};
use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, pos2, vec2};
use ro_charts::{Anchor, Chart, Mark, Paint, Scene};
use ro_i18n::Language;

use crate::rgb;

/// Число подписи диаграммы с разделителем языка.
pub fn chart_number(value: f64, language: Language) -> String {
    let text = format!("{}", (value * 1e6).round() / 1e6);
    match language {
        Language::Russian => text.replace('.', ","),
        Language::English => text,
    }
}

/// Рисует диаграмму в прямоугольнике. `scale` — точек экрана в пункте.
pub fn paint_chart(
    painter: &Painter,
    rect: Rect,
    scale: f32,
    chart: &Chart,
    number: &dyn Fn(f64) -> String,
) {
    let size = rect.size() / scale;
    let scene = Scene::build(chart, f64::from(size.x), f64::from(size.y), number);
    let at = |x: f64, y: f64| -> Pos2 { rect.min + vec2(x as f32, y as f32) * scale };
    let color = |paint: Paint| rgb(chart.color(paint));
    let painter = painter.with_clip_rect(rect.intersect(painter.clip_rect()));
    for mark in &scene.marks {
        match mark {
            Mark::Rect {
                x,
                y,
                width,
                height,
                paint,
            } => {
                let area = Rect::from_min_max(at(*x, *y), at(x + width, y + height));
                painter.rect_filled(area, 0.0, color(*paint));
            }
            Mark::Line {
                points,
                width,
                paint,
            } => {
                let points = points.iter().map(|(x, y)| at(*x, *y)).collect();
                painter.line(points, Stroke::new(*width as f32 * scale, color(*paint)));
            }
            Mark::Sector { points, paint } => {
                let points = points.iter().map(|(x, y)| at(*x, *y)).collect();
                let color = color(*paint);
                // Обводка того же цвета закрывает щель между соседними кусками.
                let line = Stroke::new(0.5, color);
                painter.add(Shape::Path(PathShape::convex_polygon(points, color, line)));
            }
            Mark::Polygon { points, paint } => polygon(&painter, points, &at, color(*paint)),
            Mark::Dot {
                x,
                y,
                radius,
                paint,
            } => {
                painter.circle_filled(at(*x, *y), *radius as f32 * scale, color(*paint));
            }
            Mark::Bubble {
                x,
                y,
                radius,
                paint,
            } => {
                let (at, radius) = (at(*x, *y), *radius as f32 * scale);
                let color = color(*paint);
                painter.circle(
                    at,
                    radius,
                    color.gamma_multiply(0.6),
                    Stroke::new(scale, color),
                );
            }
            Mark::Upright {
                x,
                y,
                size,
                text,
                paint,
            } => {
                let font = FontId::proportional(*size as f32 * scale);
                let galley = painter.layout_no_wrap(text.clone(), font, color(*paint));
                // Поворот идёт вокруг левого верхнего угла строки.
                let corner = at(*x, *y) + vec2(-galley.size().y, galley.size().x) / 2.0;
                let shape = TextShape::new(corner, galley, color(*paint));
                painter.add(shape.with_angle(-std::f32::consts::FRAC_PI_2));
            }
            Mark::Text {
                x,
                y,
                size,
                anchor,
                text,
                paint,
            } => {
                let align = match anchor {
                    Anchor::Start => Align2::LEFT_CENTER,
                    Anchor::Middle => Align2::CENTER_CENTER,
                    Anchor::End => Align2::RIGHT_CENTER,
                };
                let font = FontId::proportional(*size as f32 * scale);
                painter.text(
                    pos2(at(*x, *y).x, at(*x, *y).y),
                    align,
                    text,
                    font,
                    color(*paint),
                );
            }
        }
    }
}

/// egui закрашивает только выпуклые фигуры, поэтому область под графиком
/// режется на полосы.
fn polygon(
    painter: &Painter,
    points: &[(f64, f64)],
    at: &dyn Fn(f64, f64) -> Pos2,
    color: Color32,
) {
    let points: Vec<Pos2> = points.iter().map(|(x, y)| at(*x, *y)).collect();
    let fill = |points: Vec<Pos2>| {
        painter.add(Shape::Path(PathShape::convex_polygon(
            points,
            color,
            Stroke::new(0.5, color),
        )));
    };
    let half = points.len() / 2;
    let is_band = points.len() >= 4
        && points.len().is_multiple_of(2)
        && (0..half)
            .all(|index| (points[index].x - points[points.len() - 1 - index].x).abs() < 0.5);
    if is_band {
        for index in 1..half {
            let last = points.len() - 1;
            let corners = [index - 1, index, last - index, last - index + 1];
            fill(corners.map(|corner| points[corner]).to_vec());
        }
        return;
    }
    for pair in points[1..].windows(2) {
        fill(vec![points[0], pair[0], pair[1]]);
    }
}
