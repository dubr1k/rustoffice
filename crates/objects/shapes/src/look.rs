//! Заливка, линия и вид фигуры целиком.

use crate::{Color, Effects, Solid, Theme};

#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Stop {
    /// Место на оси в стотысячных долях.
    pub at: u32,
    pub color: Color,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum GradientKind {
    /// Угол оси по часовой стрелке в шестидесятитысячных долях градуса.
    /// `scaled` — угол растягивается вместе с фигурой.
    Linear {
        angle: i32,
        scaled: bool,
    },
    /// Круги от прямоугольника `focus` к краям. Отступы — в стотысячных долях.
    Circle {
        focus: [i32; 4],
    },
    Rectangle {
        focus: [i32; 4],
    },
    /// Повторяет контур фигуры. Показывается как прямоугольный.
    Shape {
        focus: [i32; 4],
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Gradient {
    pub kind: GradientKind,
    pub stops: Vec<Stop>,
    /// Поворачивается ли вместе с фигурой.
    pub turns: bool,
}

/// Сколько отрезано от каждой стороны изображения, в стотысячных долях:
/// слева, сверху, справа, снизу. Отрицательное значение добавляет поле.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize,
)]
pub struct Crop {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Crop {
    pub fn is_empty(self) -> bool {
        self == Self::default()
    }
}

impl From<[i32; 4]> for Crop {
    /// Доли слева, сверху, справа и снизу.
    fn from([left, top, right, bottom]: [i32; 4]) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }
}

/// Поправка изображения при показе.
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Tone {
    /// Непрозрачность в стотысячных долях.
    pub opacity: u32,
    /// Цвета, которыми заменяются тёмное и светлое.
    pub duotone: Option<Box<[Color; 2]>>,
    #[serde(default)]
    pub correction: crate::Correction,
}

impl Default for Tone {
    fn default() -> Self {
        Self {
            opacity: 100_000,
            duotone: None,
            correction: Default::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize)]
pub enum Fill {
    #[default]
    None,
    Solid(Color),
    Gradient(Gradient),
    /// Изображение из части файла.
    Picture {
        resource: String,
        crop: Crop,
        /// Повторяется плиткой, а не растягивается.
        is_tiled: bool,
        tone: Tone,
    },
    /// Штриховка: имя узора, цвет линий и цвет фона.
    Pattern {
        name: String,
        front: Color,
        back: Color,
    },
}

impl Fill {
    pub fn is_none(&self) -> bool {
        *self == Self::None
    }

    /// Один цвет, по которому заливку можно назвать: для палитры и подсчётов.
    pub fn color(&self) -> Option<&Color> {
        match self {
            Self::Solid(color) | Self::Pattern { front: color, .. } => Some(color),
            Self::Gradient(gradient) => gradient.stops.first().map(|stop| &stop.color),
            Self::None | Self::Picture { .. } => None,
        }
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize,
)]
pub enum Dash {
    #[default]
    Solid,
    Dot,
    Dash,
    DashDot,
    LongDash,
    LongDashDot,
    LongDashDotDot,
    SystemDash,
    SystemDot,
    SystemDashDot,
    SystemDashDotDot,
}

impl Dash {
    pub const ALL: [Dash; 11] = [
        Self::Solid,
        Self::SystemDot,
        Self::SystemDash,
        Self::Dash,
        Self::DashDot,
        Self::LongDash,
        Self::LongDashDot,
        Self::LongDashDotDot,
        Self::Dot,
        Self::SystemDashDot,
        Self::SystemDashDotDot,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Solid => "solid",
            Self::Dot => "dot",
            Self::Dash => "dash",
            Self::DashDot => "dashDot",
            Self::LongDash => "lgDash",
            Self::LongDashDot => "lgDashDot",
            Self::LongDashDotDot => "lgDashDotDot",
            Self::SystemDash => "sysDash",
            Self::SystemDot => "sysDot",
            Self::SystemDashDot => "sysDashDot",
            Self::SystemDashDotDot => "sysDashDotDot",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|dash| dash.name() == name)
    }

    /// Штрихи и пробелы в толщинах линии.
    pub fn pattern(self) -> &'static [f64] {
        match self {
            Self::Solid => &[],
            Self::Dot => &[1.0, 3.0],
            Self::Dash => &[4.0, 3.0],
            Self::DashDot => &[4.0, 3.0, 1.0, 3.0],
            Self::LongDash => &[8.0, 3.0],
            Self::LongDashDot => &[8.0, 3.0, 1.0, 3.0],
            Self::LongDashDotDot => &[8.0, 3.0, 1.0, 3.0, 1.0, 3.0],
            Self::SystemDash => &[3.0, 1.0],
            Self::SystemDot => &[1.0, 1.0],
            Self::SystemDashDot => &[3.0, 1.0, 1.0, 1.0],
            Self::SystemDashDotDot => &[3.0, 1.0, 1.0, 1.0, 1.0, 1.0],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum ArrowKind {
    Triangle,
    /// Треугольник с выемкой.
    Stealth,
    Diamond,
    Oval,
    /// Две линии без заливки.
    Open,
}

/// Наконечник линии. Ширина и длина — 0 (малая), 1 или 2 (большая).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Arrow {
    pub kind: ArrowKind,
    pub width: u8,
    pub length: u8,
}

impl Arrow {
    pub fn new(kind: ArrowKind) -> Self {
        Self {
            kind,
            width: 1,
            length: 1,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Line {
    pub fill: Fill,
    /// Толщина в EMU.
    pub width: i64,
    pub dash: Dash,
    /// Наконечник в начале и в конце.
    pub head: Option<Arrow>,
    pub tail: Option<Arrow>,
    pub is_round: bool,
}

impl Default for Line {
    fn default() -> Self {
        Self {
            fill: Fill::None,
            width: 9525,
            dash: Dash::Solid,
            head: None,
            tail: None,
            is_round: false,
        }
    }
}

impl Line {
    pub fn solid(color: impl Into<Color>, width: i64) -> Self {
        Self {
            fill: Fill::Solid(color.into()),
            width,
            ..Self::default()
        }
    }

    pub fn is_none(&self) -> bool {
        self.fill.is_none()
    }
}

/// Вид одной фигуры.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize)]
pub struct Look {
    pub fill: Fill,
    pub line: Line,
    pub effects: Effects,
    pub solid: Option<Solid>,
}

impl Look {
    pub fn is_empty(&self) -> bool {
        self.fill.is_none() && self.line.is_none() && self.effects.shadow.is_none()
    }

    /// Вид зависит от силуэта: одной заливкой и линией его не нарисовать.
    pub fn needs_raster(&self) -> bool {
        let solid = self.solid.as_ref();
        !self.effects.is_empty()
            || solid.is_some_and(|solid| solid.top.is_some() || solid.contour > 0)
    }
}

/// Фон слайда, макета или образца.
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Backdrop {
    pub fill: Fill,
}

impl Backdrop {
    pub fn solid(color: impl Into<Color>) -> Self {
        Self {
            fill: Fill::Solid(color.into()),
        }
    }

    /// Средний цвет фона: по нему подбирают контрастные пометки.
    pub fn tone(&self, theme: &Theme) -> [u8; 3] {
        self.fill
            .color()
            .map_or([255, 255, 255], |color| color.opaque(theme))
    }
}
