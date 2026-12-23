//! Фигуры egui в элементы страницы.

mod figure;
mod mesh;
mod text;

use egui::epaint::ClippedShape;
use egui::{Color32, Pos2, Rect, Shape};
use ro_paper::{Area, Color, Drawing, Item};

use crate::fonts::Library;
use crate::textures::Textures;

/// Собирает элементы одной страницы.
pub(crate) struct Converter<'a> {
    pub library: &'a mut Library,
    pub textures: &'a mut Textures,
    /// Растр букв. Нужен для цветных знаков, которых нет в шрифтах файла.
    pub atlas: &'a dyn Fn() -> egui::ColorImage,
    pub items: Vec<Item>,
    /// Чего на странице не хватает.
    pub has_losses: bool,
    clip: Option<Area>,
}

impl<'a> Converter<'a> {
    pub fn new(
        library: &'a mut Library,
        textures: &'a mut Textures,
        atlas: &'a dyn Fn() -> egui::ColorImage,
    ) -> Self {
        Self {
            library,
            textures,
            atlas,
            items: Vec::new(),
            has_losses: false,
            clip: None,
        }
    }

    pub fn add(&mut self, own: &ClippedShape) {
        let area = area(own.clip_rect);
        if area.is_empty() {
            return;
        }
        self.clip = Some(area);
        self.shape(&own.shape);
    }

    fn push(&mut self, drawing: Drawing) {
        let clip = self.clip;
        self.items.push(Item { clip, drawing });
    }

    fn shape(&mut self, shape: &Shape) {
        match shape {
            Shape::Noop | Shape::Clear(_) => {}
            Shape::Vec(shapes) => shapes.iter().for_each(|shape| self.shape(shape)),
            Shape::Text(text) => self.text(text),
            Shape::Mesh(mesh) => self.mesh(mesh),
            Shape::Rect(rect) => self.rect(rect),
            Shape::Circle(circle) => self.circle(circle),
            Shape::Ellipse(ellipse) => self.ellipse(ellipse),
            Shape::LineSegment { points, stroke } => self.segment(*points, *stroke),
            Shape::Path(path) => self.path(path),
            Shape::QuadraticBezier(curve) => self.quadratic(curve),
            Shape::CubicBezier(curve) => self.cubic(curve),
            // Полосы переменной ширины и рисование видеокартой в документах
            // не встречаются.
            Shape::Band(_) | Shape::Callback(_) => self.has_losses = true,
        }
    }
}

fn area(rect: Rect) -> Area {
    Area {
        left: rect.left(),
        top: rect.top(),
        right: rect.right(),
        bottom: rect.bottom(),
    }
}

fn color(color: Color32) -> Color {
    color.to_srgba_unmultiplied()
}

fn point(point: Pos2) -> [f32; 2] {
    [point.x, point.y]
}
