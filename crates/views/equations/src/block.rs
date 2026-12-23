use std::sync::Arc;

use egui::{Color32, Galley, Painter, Pos2, Stroke, Vec2, pos2, vec2};

enum Mark {
    /// Левый верхний угол надписи.
    Text(Pos2, Arc<Galley>),
    Line(Vec<Pos2>, f32),
    Dot(Pos2, f32),
}

/// Часть формулы. Начало координат — базовая линия у левого края, ось Y
/// направлена вниз.
#[derive(Default)]
pub(crate) struct Block {
    pub width: f32,
    /// Размах над базовой линией.
    pub up: f32,
    /// Размах под базовой линией.
    pub down: f32,
    marks: Vec<Mark>,
}

impl Block {
    pub fn space(width: f32) -> Self {
        Self {
            width,
            ..Self::default()
        }
    }

    /// Пустое место такой высоты.
    pub fn strut(up: f32, down: f32) -> Self {
        Self {
            up,
            down,
            ..Self::default()
        }
    }

    pub fn height(&self) -> f32 {
        self.up + self.down
    }

    pub fn text(&mut self, at: Pos2, galley: Arc<Galley>) {
        self.marks.push(Mark::Text(at, galley));
    }

    pub fn line(&mut self, points: Vec<Pos2>, thickness: f32) {
        self.marks.push(Mark::Line(points, thickness));
    }

    /// Точки всех линий.
    #[cfg(test)]
    pub fn points(&self) -> Vec<Pos2> {
        let lines = self.marks.iter().filter_map(|mark| match mark {
            Mark::Line(points, _) => Some(points.clone()),
            _ => None,
        });
        lines.flatten().collect()
    }

    pub fn dot(&mut self, center: Pos2, radius: f32) {
        self.marks.push(Mark::Dot(center, radius));
    }

    /// Ставит часть в указанное место и расширяет границы.
    pub fn put(&mut self, at: Vec2, part: Block) {
        self.width = self.width.max(at.x + part.width);
        self.up = self.up.max(part.up - at.y);
        self.down = self.down.max(part.down + at.y);
        let moved = part.marks.into_iter().map(|mark| match mark {
            Mark::Text(place, galley) => Mark::Text(place + at, galley),
            Mark::Line(points, thickness) => {
                let points = points.into_iter().map(|point| point + at);
                Mark::Line(points.collect(), thickness)
            }
            Mark::Dot(center, radius) => Mark::Dot(center + at, radius),
        });
        self.marks.extend(moved);
    }

    /// Ставит часть справа на той же базовой линии.
    pub fn append(&mut self, part: Block) {
        self.put(vec2(self.width, 0.0), part);
    }
}

/// Готовая к показу формула.
pub struct Drawing {
    pub(crate) block: Block,
    pub(crate) color: Color32,
}

impl Drawing {
    pub fn width(&self) -> f32 {
        self.block.width
    }

    /// Высота над базовой линией.
    pub fn up(&self) -> f32 {
        self.block.up
    }

    /// Глубина под базовой линией.
    pub fn down(&self) -> f32 {
        self.block.down
    }

    /// `origin` — левый край базовой линии.
    pub fn paint(&self, painter: &Painter, origin: Pos2) {
        let shift = origin.to_vec2();
        for mark in &self.block.marks {
            match mark {
                Mark::Text(at, galley) => {
                    painter.galley(*at + shift, galley.clone(), self.color);
                }
                Mark::Line(points, thickness) => {
                    let points: Vec<Pos2> = points.iter().map(|point| *point + shift).collect();
                    let stroke = Stroke::new(*thickness, self.color);
                    painter.line(points, stroke);
                }
                Mark::Dot(center, radius) => {
                    let center = pos2(center.x + shift.x, center.y + shift.y);
                    painter.circle_filled(center, *radius, self.color);
                }
            }
        }
    }
}
