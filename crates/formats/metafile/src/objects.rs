//! Перья, кисти и шрифты GDI.

use crate::drawing::Dash;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Pen {
    pub color: [u8; 3],
    /// В единицах рисунка. Ноль — одна точка устройства.
    pub width: f64,
    pub dash: Dash,
    pub is_round: bool,
}

impl Pen {
    pub const BLACK: Self = Self {
        color: [0; 3],
        width: 0.0,
        dash: Dash::Solid,
        is_round: true,
    };

    /// `None` — линия не рисуется.
    pub fn new(style: u32, width: f64, color: [u8; 3]) -> Option<Self> {
        let dash = match style & 0xF {
            1 => Dash::Dash,
            2 => Dash::Dot,
            3 => Dash::DashDot,
            4 => Dash::DashDotDot,
            5 => return None,
            _ => Dash::Solid,
        };
        Some(Self {
            color,
            width: width.abs(),
            dash,
            // Концы: круглый, квадратный, плоский.
            is_round: style & 0xF00 == 0,
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Font {
    pub family: String,
    pub height: f64,
    /// Наклон строки в градусах против часовой стрелки.
    pub angle: f64,
    pub is_bold: bool,
    pub is_italic: bool,
    pub is_underlined: bool,
    pub is_struck: bool,
    pub charset: u8,
}

impl Default for Font {
    fn default() -> Self {
        Self {
            family: String::new(),
            height: -12.0,
            angle: 0.0,
            is_bold: false,
            is_italic: false,
            is_underlined: false,
            is_struck: false,
            charset: 1,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Object {
    /// `None` — линия или заливка не рисуется.
    Pen(Option<Pen>),
    Brush(Option<[u8; 3]>),
    Font(Font),
    /// Палитра или область: занимает место в таблице, но ничего не меняет.
    Other,
}

/// Кисть по виду, цвету и штриховке. Штриховка заменяется средним цветом на
/// белом: точный рисунок зависит от устройства. Второе значение — признак
/// приблизительности.
pub(crate) fn brush(style: u32, color: [u8; 3]) -> (Object, bool) {
    match style {
        0 => (Object::Brush(Some(color)), false),
        1 => (Object::Brush(None), false),
        _ => {
            let light = |part: u8| (u16::from(part) + 3 * 255) / 4;
            let color = color.map(|part| light(part) as u8);
            (Object::Brush(Some(color)), true)
        }
    }
}

/// Стандартные объекты GDI.
pub(crate) fn stock(number: u32) -> Option<Object> {
    let brush = |level: u8| Object::Brush(Some([level; 3]));
    Some(match number {
        0 | 18 => brush(255),
        1 => brush(192),
        2 => brush(128),
        3 => brush(64),
        4 => brush(0),
        5 => Object::Brush(None),
        6 => Object::Pen(Some(Pen {
            color: [255; 3],
            ..Pen::BLACK
        })),
        7 | 19 => Object::Pen(Some(Pen::BLACK)),
        8 => Object::Pen(None),
        10 | 11 | 16 => Object::Font(Font {
            family: "Courier New".to_owned(),
            ..Font::default()
        }),
        12..=14 | 17 => Object::Font(Font::default()),
        _ => return None,
    })
}
