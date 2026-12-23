//! Связи и сообщения вместе с их концами.

use egui::epaint::PathShape;
use egui::{Color32, Painter, Pos2, Shape, Stroke, Vec2};
use ro_diagrams::{End, Stroke as Kind};

/// Длина стрелки и размер других концов.
const HEAD: f32 = 8.0;

#[derive(Clone, Copy)]
pub struct Look {
    pub stroke: Kind,
    pub color: Color32,
    /// Фон, которым закрыта середина кружка.
    pub paper: Color32,
    pub scale: f32,
}

pub fn paint(painter: &Painter, points: &[Pos2], (tail, head): (End, End), look: Look) {
    let [first, .., last] = points else {
        return;
    };
    let width = match look.stroke {
        Kind::Hidden => return,
        Kind::Thick => 2.6,
        Kind::Solid | Kind::Dotted => 1.3,
    };
    let stroke = Stroke::new((width * look.scale).max(0.8), look.color);
    if look.stroke == Kind::Dotted {
        let part = 4.0 * look.scale.max(0.3);
        painter.extend(Shape::dashed_line(points, stroke, part, part * 0.8));
    } else {
        painter.add(PathShape::line(points.to_vec(), stroke));
    }
    let start = way(points.iter().rev(), *first);
    let finish = way(points.iter(), *last);
    end(painter, tail, *first, start, stroke, look);
    end(painter, head, *last, finish, stroke, look);
}

/// Направление линии у её конца `at`.
fn way<'a>(points: impl DoubleEndedIterator<Item = &'a Pos2>, at: Pos2) -> Vec2 {
    let far = points.rev().find(|point| point.distance(at) > 2.0);
    far.map_or(Vec2::ZERO, |far| (at - *far).normalized())
}

fn end(painter: &Painter, end: End, at: Pos2, way: Vec2, stroke: Stroke, look: Look) {
    let size = HEAD * look.scale;
    let side = way.rot90() * size * 0.45;
    let back = at - way * size;
    match end {
        End::None => {}
        End::Arrow => {
            let points = vec![at, back + side, back - side];
            painter.add(PathShape::convex_polygon(points, look.color, Stroke::NONE));
        }
        End::Open => {
            painter.add(PathShape::line(vec![back + side, at, back - side], stroke));
        }
        End::Circle => {
            let center = at - way * size * 0.5;
            painter.circle(center, size * 0.45, look.paper, stroke);
        }
        End::Cross => {
            let center = at - way * size * 0.5;
            let (along, across) = (way * size * 0.4, side * 0.9);
            for across in [across, -across] {
                painter.line_segment([center - along - across, center + along + across], stroke);
            }
        }
    }
}
