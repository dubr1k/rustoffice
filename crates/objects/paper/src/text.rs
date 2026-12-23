//! Строка букв одного шрифта, размера и цвета.

use std::fmt;
use std::ops::Range;
use std::sync::Arc;

use crate::{Color, Matrix};

/// Шрифт из файла. Байты общие для всех строк.
#[derive(Clone)]
pub struct Face {
    pub data: Arc<dyn AsRef<[u8]> + Send + Sync>,
    /// Номер шрифта в сборнике.
    pub index: u32,
    /// Положение на осях переменного шрифта.
    pub axes: Vec<([u8; 4], f32)>,
    /// Разрешает ли лицензия шрифта встраивание. Иначе буквы записываются
    /// контурами: вид тот же, но текст не ищется.
    pub may_embed: bool,
}

impl PartialEq for Face {
    fn eq(&self, other: &Self) -> bool {
        let start = |face: &Self| (*face.data).as_ref().as_ptr();
        start(self) == start(other) && self.index == other.index && self.axes == other.axes
    }
}

impl fmt::Debug for Face {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let length = (*self.data).as_ref().len();
        write!(f, "Face({length} байт, {}, {:?})", self.index, self.axes)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub face: Arc<Face>,
    pub size: f32,
    pub color: Color,
    /// Начало базовой линии на странице вместе с поворотом и наклоном.
    pub place: Matrix,
    /// Текст строки. По нему ищут и копируют в готовом файле.
    pub text: String,
    /// Буквы слева направо.
    pub glyphs: Vec<Glyph>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Glyph {
    /// Номер в шрифте.
    pub id: u32,
    /// Символы `text`, которые показывает эта буква, в байтах.
    pub source: Range<usize>,
    /// Место от начала базовой линии.
    pub at: [f32; 2],
    /// Ширина вместе с промежутком до следующей буквы.
    pub advance: f32,
}
