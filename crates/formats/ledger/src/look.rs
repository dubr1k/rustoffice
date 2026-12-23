//! Полное оформление ячейки.

use ro_sheets::BorderLine;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum Underline {
    #[default]
    None,
    Single,
    Double,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum Script {
    #[default]
    Normal,
    Above,
    Below,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Font {
    pub name: String,
    /// Кегль в пунктах.
    pub size: f64,
    pub bold: bool,
    pub italic: bool,
    pub underline: Underline,
    pub strike: bool,
    pub script: Script,
    /// `None` — цвет по умолчанию.
    pub color: Option<[u8; 3]>,
}

impl Default for Font {
    fn default() -> Self {
        Self {
            name: "Calibri".to_owned(),
            size: 11.0,
            bold: false,
            italic: false,
            underline: Underline::None,
            strike: false,
            script: Script::Normal,
            color: None,
        }
    }
}

/// Линия границы. Без цвета она автоматическая.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Edge {
    pub line: BorderLine,
    pub color: Option<[u8; 3]>,
}

/// Границы ячейки.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct Edges {
    /// Слева, справа, сверху и снизу.
    pub sides: [Option<Edge>; 4],
    pub diagonal: Option<Edge>,
    /// Идёт ли диагональ вверх и вниз.
    pub rises: bool,
    pub falls: bool,
}

/// Заливка одним цветом. Узор передаётся средним цветом.
pub type Fill = Option<[u8; 3]>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum Align {
    /// По виду значения.
    #[default]
    General,
    Left,
    Center,
    Right,
    Fill,
    Justify,
    /// По центру нескольких ячеек.
    Across,
    Distributed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum VerticalAlign {
    Top,
    Center,
    #[default]
    Bottom,
    Justify,
    Distributed,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Look {
    /// Код формата в английской записи Excel.
    pub number: String,
    pub font: Font,
    pub fill: Fill,
    pub edges: Edges,
    pub horizontal: Align,
    pub vertical: VerticalAlign,
    pub wrap: bool,
    pub shrinks: bool,
    /// Градусы против часовой стрелки от -90 до 90, 255 — буквы столбиком.
    pub rotation: i16,
    pub indent: u8,
    pub is_locked: bool,
    pub hides_formula: bool,
}

impl Look {
    /// Значение поворота для букв, стоящих друг под другом.
    pub const STACKED: i16 = 255;
}

impl Default for Look {
    fn default() -> Self {
        Self {
            number: "General".to_owned(),
            font: Font::default(),
            fill: None,
            edges: Edges::default(),
            horizontal: Align::General,
            vertical: VerticalAlign::Bottom,
            wrap: false,
            shrinks: false,
            rotation: 0,
            indent: 0,
            is_locked: true,
            hides_formula: false,
        }
    }
}
