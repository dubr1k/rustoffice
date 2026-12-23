//! Значки условного форматирования. Рисуются фигурами, поэтому чётки при
//! любом масштабе.

use std::f32::consts::{FRAC_PI_2, TAU};

use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, Vec2, pos2, vec2};
use ro_sheets::{IconLook, IconSet};

const GREEN: Color32 = Color32::from_rgb(0x4E, 0xA7, 0x2E);
const YELLOW: Color32 = Color32::from_rgb(0xE8, 0xB0, 0x1C);
const RED: Color32 = Color32::from_rgb(0xD6, 0x3B, 0x32);
const GRAY: Color32 = Color32::from_rgb(0x7A, 0x7A, 0x7A);
const PALE: Color32 = Color32::from_rgb(0xC4, 0xC4, 0xC4);
const PINK: Color32 = Color32::from_rgb(0xE8, 0xA3, 0x9B);
const DARK: Color32 = Color32::from_rgb(0x40, 0x40, 0x40);
const BLUE: Color32 = Color32::from_rgb(0x3F, 0x6F, 0xB5);

/// Рисует значок в квадрате.
pub fn paint_icon(painter: &Painter, rect: Rect, icon: IconLook) {
    let IconLook { set, index } = icon;
    let last = set.count() - 1;
    let index = index.min(last);
    let light = [RED, YELLOW, GREEN][(index * 2 / last.max(1)).min(2)];
    let center = rect.center();
    let radius = rect.width() * 0.45;
    match set {
        IconSet::Arrows3 | IconSet::Arrows4 | IconSet::Arrows5 => {
            arrow(painter, rect, index, last, light);
        }
        IconSet::GrayArrows3 | IconSet::GrayArrows4 | IconSet::GrayArrows5 => {
            arrow(painter, rect, index, last, GRAY);
        }
        IconSet::Flags3 => flag(painter, rect, light),
        IconSet::Lights3 => circle(painter, center, radius, light),
        IconSet::FramedLights3 => {
            painter.rect_filled(rect, rect.width() * 0.2, DARK);
            circle(painter, center, radius * 0.75, light);
        }
        IconSet::Lights4 => {
            let color = [DARK, RED, YELLOW, GREEN][index];
            circle(painter, center, radius, color);
        }
        IconSet::RedToBlack4 => {
            let color = [DARK, GRAY, PINK, RED][index];
            circle(painter, center, radius, color);
        }
        IconSet::Signs3 => match index {
            0 => polygon(
                painter,
                rect,
                &[(0.5, 0.05), (0.95, 0.5), (0.5, 0.95), (0.05, 0.5)],
                RED,
            ),
            1 => polygon(
                painter,
                rect,
                &[(0.5, 0.08), (0.96, 0.92), (0.04, 0.92)],
                YELLOW,
            ),
            _ => circle(painter, center, radius, GREEN),
        },
        IconSet::RoundSymbols3 => {
            circle(painter, center, radius, light);
            symbol(painter, rect.scale_from_center(0.6), index, Color32::WHITE);
        }
        IconSet::Symbols3 => symbol(painter, rect.scale_from_center(0.85), index, light),
        IconSet::Rating4 | IconSet::Rating5 => rating(painter, rect, index, last),
        IconSet::Quarters5 => quarters(painter, center, radius, last - index),
    }
}

fn at(rect: Rect, (x, y): (f32, f32)) -> Pos2 {
    pos2(
        rect.left() + rect.width() * x,
        rect.top() + rect.height() * y,
    )
}

fn polygon(painter: &Painter, rect: Rect, points: &[(f32, f32)], color: Color32) {
    let points = points.iter().map(|point| at(rect, *point)).collect();
    painter.add(Shape::convex_polygon(points, color, Stroke::NONE));
}

fn circle(painter: &Painter, center: Pos2, radius: f32, color: Color32) {
    painter.circle_filled(center, radius, color);
}

/// Стрелка от направленной вниз у первого значка до направленной вверх у
/// последнего.
fn arrow(painter: &Painter, rect: Rect, index: usize, last: usize, color: Color32) {
    let turn = 0.5 - index as f32 / last.max(1) as f32;
    let angle = turn * 2.0 * FRAC_PI_2;
    let along = vec2(angle.cos(), angle.sin());
    let across = vec2(-along.y, along.x);
    let size = rect.width();
    let place = |forward: f32, aside: f32| -> Pos2 {
        rect.center() + (along * forward + across * aside) * size
    };
    let head = vec![place(0.46, 0.0), place(0.0, 0.42), place(0.0, -0.42)];
    painter.add(Shape::convex_polygon(head, color, Stroke::NONE));
    let shaft = vec![
        place(0.05, 0.16),
        place(-0.44, 0.16),
        place(-0.44, -0.16),
        place(0.05, -0.16),
    ];
    painter.add(Shape::convex_polygon(shaft, color, Stroke::NONE));
}

fn flag(painter: &Painter, rect: Rect, color: Color32) {
    polygon(
        painter,
        rect,
        &[(0.25, 0.08), (0.92, 0.32), (0.25, 0.58)],
        color,
    );
    let line = Stroke::new((rect.width() * 0.1).max(1.0), DARK);
    painter.line_segment([at(rect, (0.2, 0.05)), at(rect, (0.2, 0.95))], line);
}

/// Крест, восклицательный знак и галочка.
fn symbol(painter: &Painter, rect: Rect, index: usize, color: Color32) {
    let line = Stroke::new((rect.width() * 0.2).max(1.0), color);
    let stroke = |points: &[(f32, f32)]| {
        let points: Vec<Pos2> = points.iter().map(|point| at(rect, *point)).collect();
        painter.add(Shape::line(points, line));
    };
    match index {
        0 => {
            stroke(&[(0.15, 0.15), (0.85, 0.85)]);
            stroke(&[(0.85, 0.15), (0.15, 0.85)]);
        }
        1 => {
            stroke(&[(0.5, 0.05), (0.5, 0.62)]);
            painter.circle_filled(at(rect, (0.5, 0.88)), line.width * 0.6, color);
        }
        _ => stroke(&[(0.1, 0.55), (0.4, 0.85), (0.9, 0.15)]),
    }
}

/// Столбики разной высоты: закрашено столько, каков номер значка.
fn rating(painter: &Painter, rect: Rect, index: usize, last: usize) {
    // В наборе из пяти у наименьших значений не закрашен ни один столбик.
    let filled = if last == 4 { index } else { index + 1 };
    for bar in 0..4 {
        let (left, height) = (bar as f32 * 0.25, 0.25 + bar as f32 * 0.25);
        let low = at(rect, (left + 0.02, 1.0 - height));
        let high = at(rect, (left + 0.22, 1.0));
        let color = if bar < filled { BLUE } else { PALE };
        painter.rect_filled(Rect::from_min_max(low, high), 0.0, color);
    }
}

/// Круг, в котором закрашено `count` четвертей.
fn quarters(painter: &Painter, center: Pos2, radius: f32, count: usize) {
    painter.circle(center, radius, Color32::WHITE, Stroke::new(1.0, DARK));
    if count >= 4 {
        return circle(painter, center, radius, DARK);
    }
    const STEPS: usize = 8;
    for quarter in 0..count {
        let start = quarter as f32 * FRAC_PI_2 - FRAC_PI_2;
        let mut points = vec![center];
        points.extend((0..=STEPS).map(|step| {
            let angle = start + TAU / 4.0 * step as f32 / STEPS as f32;
            center + Vec2::angled(angle) * radius
        }));
        painter.add(Shape::convex_polygon(points, DARK, Stroke::NONE));
    }
}
