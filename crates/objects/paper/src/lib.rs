//! Готовые страницы для экспорта и печати.
//!
//! Здесь уже нет абзацев, ячеек и слайдов: только строки букв с их местом,
//! контуры и изображения. Кто рисует страницу и в какой формат она пойдёт,
//! модель не знает. Длины в пунктах, начало в левом верхнем углу, ось Y
//! направлена вниз.

mod extent;
mod matrix;
mod split;
mod text;

use std::fmt;
use std::sync::Arc;

pub use matrix::Matrix;
pub use split::{Frame, Parts};
pub use text::{Face, Glyph, Line};

/// Красный, зелёный, синий и непрозрачность.
pub type Color = [u8; 4];

/// Все страницы одного документа.
#[derive(Debug, Clone, Default)]
pub struct Booklet {
    pub title: Option<String>,
    pub author: Option<String>,
    /// Язык текста, например `ru`.
    pub language: Option<String>,
    pub leaves: Vec<Leaf>,
    /// Оглавление по порядку страниц.
    pub outline: Vec<Heading>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Heading {
    /// Уровень с нуля.
    pub level: usize,
    pub text: String,
    pub spot: Spot,
}

/// Место на странице с номером от нуля.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spot {
    pub leaf: usize,
    pub top: f32,
}

/// Одна страница.
#[derive(Debug, Clone, Default)]
pub struct Leaf {
    pub width: f32,
    pub height: f32,
    /// Следующее рисуется поверх предыдущего.
    pub items: Vec<Item>,
    pub links: Vec<Link>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Link {
    pub area: Area,
    pub target: Target,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Target {
    Address(String),
    Spot(Spot),
}

/// Прямоугольник со сторонами вдоль краёв страницы.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Area {
    pub fn is_empty(&self) -> bool {
        // Сравнение ложно и для нечисловых координат.
        !(self.right > self.left && self.bottom > self.top)
    }

    pub fn contains(&self, other: &Self) -> bool {
        self.left <= other.left
            && self.top <= other.top
            && self.right >= other.right
            && self.bottom >= other.bottom
    }
}

#[derive(Debug, Clone)]
pub struct Item {
    /// Видимая часть страницы. `None` — вся.
    pub clip: Option<Area>,
    pub drawing: Drawing,
}

#[derive(Debug, Clone)]
pub enum Drawing {
    Line(Line),
    Contour(Contour),
    Picture(Picture),
}

/// Контур с заливкой и обводкой.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Contour {
    pub steps: Vec<Step>,
    pub fill: Option<Color>,
    pub stroke: Option<Stroke>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Step {
    Move([f32; 2]),
    Line([f32; 2]),
    /// Две управляющие точки и конец.
    Curve([[f32; 2]; 3]),
    Close,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stroke {
    pub width: f32,
    pub color: Color,
}

/// Изображение на странице.
#[derive(Debug, Clone)]
pub struct Picture {
    pub pixels: Arc<Pixels>,
    /// Куда попадает квадрат со стороной 1, на который натянуто изображение
    /// целиком.
    pub place: Matrix,
    /// Видимая часть, если показано не всё изображение.
    pub cut: Option<Vec<Step>>,
    /// Непрозрачность от 0 до 1.
    pub opacity: f32,
}

/// Точки изображения по строкам сверху вниз.
#[derive(Clone, PartialEq, Eq)]
pub struct Pixels {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

impl Pixels {
    /// `None` — число байтов не совпадает с размером или он нулевой.
    pub fn new(width: u32, height: u32, rgba: Vec<u8>) -> Option<Self> {
        let count = usize::try_from(width)
            .ok()?
            .checked_mul(usize::try_from(height).ok()?)?
            .checked_mul(4)?;
        (count > 0 && count == rgba.len()).then_some(Self {
            width,
            height,
            rgba,
        })
    }

    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    pub fn rgba(&self) -> &[u8] {
        &self.rgba
    }
}

impl fmt::Debug for Pixels {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Pixels({} × {})", self.width, self.height)
    }
}

impl Leaf {
    /// Текст страницы по порядку рисования, строка на строку.
    pub fn text(&self) -> String {
        let mut output = String::new();
        for item in &self.items {
            if let Drawing::Line(line) = &item.drawing {
                output.push_str(&line.text);
                output.push('\n');
            }
        }
        output
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pixels_match_their_size() {
        assert!(Pixels::new(2, 1, vec![0; 8]).is_some());
        assert!(Pixels::new(2, 1, vec![0; 7]).is_none());
        assert!(Pixels::new(0, 1, Vec::new()).is_none());
        assert!(Pixels::new(u32::MAX, u32::MAX, Vec::new()).is_none());
    }

    #[test]
    fn broken_areas_are_empty() {
        let area = |right| Area {
            left: 0.0,
            top: 0.0,
            right,
            bottom: 1.0,
        };
        assert!(!area(1.0).is_empty());
        assert!(area(0.0).is_empty());
        assert!(area(f32::NAN).is_empty());
    }
}
