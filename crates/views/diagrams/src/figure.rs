//! Контуры узлов, рамок и долей круга.

use egui::epaint::{Mesh, PathShape};
use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, pos2, vec2};
use ro_diagrams::NodeShape;
use ro_diagrams_layout::{Outline, Paint};
use ro_view_kit::Colors;

use crate::{mix, series};

/// Точек на четверти круга и на четверти эллипса.
const ARC: usize = 12;

pub fn shape(painter: &Painter, outline: Outline, rect: Rect, paint: Paint, colors: &Colors) {
    let fill = match paint {
        Paint::Node => mix(colors.surface, colors.accent, 0.12),
        Paint::Group => mix(colors.surface, colors.weak, 0.06),
        Paint::Note => mix(colors.surface, colors.warning, 0.16),
        Paint::Paper => colors.surface,
        Paint::Series(index) => series(index, colors),
    };
    let edge = match paint {
        Paint::Node => mix(colors.surface, colors.accent, 0.7),
        Paint::Note => mix(colors.surface, colors.warning, 0.6),
        Paint::Series(_) => fill,
        Paint::Group | Paint::Paper => colors.border,
    };
    let stroke = Stroke::new(1.2, edge);
    match outline {
        Outline::Node(shape) => node(painter, shape, rect, fill, stroke, colors),
        Outline::Note => framed(painter, rect, 2.0, fill, stroke),
        Outline::Frame => framed(painter, rect, 4.0, fill, stroke),
        Outline::Person => person(painter, rect, fill, stroke),
    }
}

fn framed(painter: &Painter, rect: Rect, radius: f32, fill: Color32, stroke: Stroke) {
    painter.rect(rect, radius, fill, stroke, StrokeKind::Middle);
}

fn node(
    painter: &Painter,
    shape: NodeShape,
    rect: Rect,
    fill: Color32,
    stroke: Stroke,
    colors: &Colors,
) {
    let (left, right) = (rect.left(), rect.right());
    let (top, bottom) = (rect.top(), rect.bottom());
    let middle = rect.center();
    let polygon = |points: Vec<Pos2>| {
        painter.add(PathShape::convex_polygon(points, fill, stroke));
    };
    let slant = rect.height() * 0.4;
    match shape {
        NodeShape::Box => framed(painter, rect, 0.0, fill, stroke),
        NodeShape::Round => framed(painter, rect, 6.0, fill, stroke),
        NodeShape::Stadium => framed(painter, rect, rect.height() / 2.0, fill, stroke),
        NodeShape::Subroutine => {
            framed(painter, rect, 0.0, fill, stroke);
            let inset = rect.width().min(rect.height()) * 0.18;
            for x in [left + inset, right - inset] {
                painter.vline(x, rect.y_range(), stroke);
            }
        }
        NodeShape::Circle => {
            painter.circle(middle, rect.width() / 2.0, fill, stroke);
        }
        NodeShape::DoubleCircle => {
            painter.circle(middle, rect.width() / 2.0, fill, stroke);
            painter.circle_stroke(middle, rect.width() * 0.44, stroke);
        }
        NodeShape::Diamond => polygon(vec![
            pos2(middle.x, top),
            pos2(right, middle.y),
            pos2(middle.x, bottom),
            pos2(left, middle.y),
        ]),
        NodeShape::Hexagon => {
            let inset = rect.height() * 0.3;
            polygon(vec![
                pos2(left + inset, top),
                pos2(right - inset, top),
                pos2(right, middle.y),
                pos2(right - inset, bottom),
                pos2(left + inset, bottom),
                pos2(left, middle.y),
            ]);
        }
        NodeShape::Parallelogram => polygon(vec![
            pos2(left + slant, top),
            pos2(right, top),
            pos2(right - slant, bottom),
            pos2(left, bottom),
        ]),
        NodeShape::ParallelogramBack => polygon(vec![
            pos2(left, top),
            pos2(right - slant, top),
            pos2(right, bottom),
            pos2(left + slant, bottom),
        ]),
        NodeShape::Trapezoid => polygon(vec![
            pos2(left + slant, top),
            pos2(right - slant, top),
            pos2(right, bottom),
            pos2(left, bottom),
        ]),
        NodeShape::TrapezoidBack => polygon(vec![
            pos2(left, top),
            pos2(right, top),
            pos2(right - slant, bottom),
            pos2(left + slant, bottom),
        ]),
        NodeShape::Flag => flag(painter, rect, fill, stroke),
        NodeShape::Cylinder => cylinder(painter, rect, fill, stroke),
        NodeShape::Start => {
            painter.circle_filled(middle, rect.width() / 2.0, colors.text);
        }
        NodeShape::Finish => {
            let ring = Stroke::new(1.5, colors.text);
            painter.circle_stroke(middle, rect.width() / 2.0, ring);
            painter.circle_filled(middle, rect.width() * 0.3, colors.text);
        }
        NodeShape::Bar => {
            painter.rect_filled(rect, 1.0, colors.text);
        }
    }
}

/// Вырез слева делает контур невыпуклым, поэтому заливка — из двух половин.
fn flag(painter: &Painter, rect: Rect, fill: Color32, stroke: Stroke) {
    let notch = pos2(rect.left() + rect.height() * 0.3, rect.center().y);
    let edge = pos2(rect.right(), rect.center().y);
    let halves = [
        vec![rect.left_top(), rect.right_top(), edge, notch],
        vec![notch, edge, rect.right_bottom(), rect.left_bottom()],
    ];
    for half in halves {
        painter.add(PathShape::convex_polygon(half, fill, Stroke::NONE));
    }
    let outline = vec![
        rect.left_top(),
        rect.right_top(),
        rect.right_bottom(),
        rect.left_bottom(),
        notch,
    ];
    painter.add(PathShape::closed_line(outline, stroke));
}

fn cylinder(painter: &Painter, rect: Rect, fill: Color32, stroke: Stroke) {
    let half = vec2(rect.width() / 2.0, (rect.height() * 0.14).min(10.0));
    let arc = |y: f32, from: f32, to: f32| {
        (0..=2 * ARC).map(move |step| {
            let angle = from + (to - from) * step as f32 / (2 * ARC) as f32;
            pos2(rect.center().x, y) + vec2(angle.cos(), angle.sin()) * half
        })
    };
    let pi = std::f32::consts::PI;
    let (top, bottom) = (rect.top() + half.y, rect.bottom() - half.y);
    let body: Vec<Pos2> = arc(top, pi, 2.0 * pi).chain(arc(bottom, 0.0, pi)).collect();
    painter.add(PathShape::convex_polygon(body, fill, stroke));
    painter.add(PathShape::line(arc(top, 0.0, pi).collect(), stroke));
}

fn person(painter: &Painter, rect: Rect, fill: Color32, stroke: Stroke) {
    let radius = rect.height() * 0.2;
    let x = rect.center().x;
    let neck = rect.top() + 2.0 * radius;
    let hips = rect.top() + rect.height() * 0.7;
    let arms = neck + (hips - neck) * 0.35;
    painter.circle(pos2(x, rect.top() + radius), radius, fill, stroke);
    painter.line_segment([pos2(x, neck), pos2(x, hips)], stroke);
    painter.line_segment([pos2(rect.left(), arms), pos2(rect.right(), arms)], stroke);
    for side in [rect.left() + 3.0, rect.right() - 3.0] {
        painter.line_segment([pos2(x, hips), pos2(side, rect.bottom())], stroke);
    }
}

/// Доля круга. Она бывает невыпуклой, поэтому собрана из узких треугольников.
pub fn sector(
    painter: &Painter,
    center: Pos2,
    radius: f32,
    (from, to): (f32, f32),
    fill: Color32,
    gap: Color32,
) {
    let count = (((to - from) / std::f32::consts::FRAC_PI_2 * ARC as f32 * 2.0).ceil()).max(1.0);
    let count = count as u32;
    let point = |step: u32| {
        let angle = from + (to - from) * step as f32 / count as f32;
        center + vec2(angle.sin(), -angle.cos()) * radius
    };
    let mut mesh = Mesh::default();
    mesh.colored_vertex(center, fill);
    for step in 0..=count {
        mesh.colored_vertex(point(step), fill);
    }
    for step in 1..=count {
        mesh.add_triangle(0, step, step + 1);
    }
    painter.add(Shape::mesh(mesh));
    // Просвет между долями заодно сглаживает их края.
    let line = Stroke::new(1.5, gap);
    painter.line_segment([center, point(0)], line);
    painter.line_segment([center, point(count)], line);
    let edge: Vec<Pos2> = (0..=count).map(point).collect();
    painter.add(PathShape::line(edge, Stroke::new(1.0, fill)));
}
