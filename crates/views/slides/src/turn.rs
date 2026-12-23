//! Поворот фигуры вокруг её середины.

use egui::emath::Rot2;
use egui::{Pos2, Rect, Shape, Stroke, Vec2};

#[derive(Debug, Clone, Copy)]
pub(crate) struct Turn {
    pub center: Pos2,
    /// Угол в радианах по часовой стрелке.
    pub angle: f32,
}

impl Turn {
    pub fn new(center: Pos2, degrees: f64) -> Self {
        Self {
            center,
            angle: (degrees % 360.0).to_radians() as f32,
        }
    }

    /// Место точки фигуры на экране.
    pub fn apply(&self, point: Pos2) -> Pos2 {
        self.center + Rot2::from_angle(self.angle) * (point - self.center)
    }

    /// Точка экрана в осях неповёрнутой фигуры.
    pub fn undo(&self, point: Pos2) -> Pos2 {
        self.center + self.undo_vec(point - self.center)
    }

    pub fn undo_vec(&self, delta: Vec2) -> Vec2 {
        Rot2::from_angle(-self.angle) * delta
    }

    pub fn corners(&self, rect: Rect) -> Vec<Pos2> {
        let corners = [
            rect.left_top(),
            rect.right_top(),
            rect.right_bottom(),
            rect.left_bottom(),
        ];
        corners.map(|corner| self.apply(corner)).to_vec()
    }

    pub fn filled(&self, rect: Rect, color: egui::Color32) -> Shape {
        match self.angle == 0.0 {
            true => Shape::rect_filled(rect, 0.0, color),
            false => Shape::convex_polygon(self.corners(rect), color, Stroke::NONE),
        }
    }
}

#[cfg(test)]
mod tests {
    use egui::pos2;

    use super::*;

    #[test]
    fn quarter_turn_goes_clockwise_and_back() {
        let turn = Turn::new(pos2(10.0, 10.0), 90.0);
        let right = turn.apply(pos2(20.0, 10.0));
        assert!((right - pos2(10.0, 20.0)).length() < 0.001);
        assert!((turn.undo(right) - pos2(20.0, 10.0)).length() < 0.001);
    }
}
