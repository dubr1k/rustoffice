//! Нарисованное: единицы — пункты, ось Y направлена вниз.

use std::sync::Arc;

#[derive(Debug, Clone, Default)]
pub struct Drawing {
    pub size: (f64, f64),
    /// Нижние первыми.
    pub items: Vec<Item>,
    /// Часть записей пропущена или показана приблизительно.
    pub is_partial: bool,
}

#[derive(Debug, Clone)]
pub struct Item {
    /// Видно только то, что внутри каждого из контуров.
    pub clips: Vec<Arc<[Step]>>,
    pub shape: Shape,
}

#[derive(Debug, Clone)]
pub enum Shape {
    Path {
        steps: Vec<Step>,
        fill: Option<Fill>,
        stroke: Option<Stroke>,
    },
    /// Растр ложится на единичный квадрат, который матрица ставит на место.
    Picture {
        pixels: Arc<Pixels>,
        place: Matrix,
    },
    Text(Lettering),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Step {
    Move([f64; 2]),
    Line([f64; 2]),
    Curve([f64; 2], [f64; 2], [f64; 2]),
    Close,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fill {
    pub color: [u8; 3],
    /// Правило чётности, иначе — ненулевого обхода.
    pub is_even_odd: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Dash {
    #[default]
    Solid,
    Dash,
    Dot,
    DashDot,
    DashDotDot,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stroke {
    pub color: [u8; 3],
    /// Ноль — самая тонкая видимая линия.
    pub width: f64,
    pub dash: Dash,
    pub is_round: bool,
}

/// Точки RGBA без предварительного умножения, строки сверху вниз.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Horizontal {
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Vertical {
    Top,
    Baseline,
    Bottom,
}

/// Одна строка текста.
#[derive(Debug, Clone, PartialEq)]
pub struct Lettering {
    pub text: String,
    /// Шаг после каждого символа в единицах строки. `None` — по шрифту.
    pub steps: Option<Vec<f64>>,
    /// Из единиц строки в пункты. Начало строки — точка привязки, ось X идёт
    /// вдоль текста.
    pub place: Matrix,
    pub family: String,
    /// Высота в единицах строки: кегль или вся высота строки.
    pub size: f64,
    pub is_line_height: bool,
    pub is_bold: bool,
    pub is_italic: bool,
    pub is_underlined: bool,
    pub is_struck: bool,
    pub color: [u8; 3],
    /// Цвет под строкой.
    pub background: Option<[u8; 3]>,
    pub horizontal: Horizontal,
    pub vertical: Vertical,
}

/// Преобразование плоскости: `x' = a·x + c·y + e`, `y' = b·x + d·y + f`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Matrix(pub [f64; 6]);

impl Matrix {
    pub const ONE: Self = Self([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    /// Сначала `first`, затем это преобразование.
    pub fn after(self, first: Self) -> Self {
        let ([a, b, c, d, e, f], [g, h, i, j, k, l]) = (self.0, first.0);
        Self([
            a * g + c * h,
            b * g + d * h,
            a * i + c * j,
            b * i + d * j,
            a * k + c * l + e,
            b * k + d * l + f,
        ])
    }

    pub fn apply(self, [x, y]: [f64; 2]) -> [f64; 2] {
        let [a, b, c, d, e, f] = self.0;
        [a * x + c * y + e, b * x + d * y + f]
    }

    /// Направление без сдвига.
    pub fn turn(self, [x, y]: [f64; 2]) -> [f64; 2] {
        let [a, b, c, d, ..] = self.0;
        [a * x + c * y, b * x + d * y]
    }

    /// Во сколько раз в среднем меняются длины.
    pub fn scale(self) -> f64 {
        let [a, b, c, d, ..] = self.0;
        (a * d - b * c).abs().sqrt()
    }

    pub fn is_finite(self) -> bool {
        self.0.iter().all(|part| part.is_finite())
    }
}
