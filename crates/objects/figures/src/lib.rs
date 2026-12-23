//! Фигура, группа и схема SmartArt поверх листа или в тексте документа. Слайд хранит свои фигуры сам:
//! у них есть образцы, заполнители и анимация.

mod change;
mod diagram;
mod group;
mod text;

pub use change::FigureChange;
pub use diagram::{Diagram, DiagramKind, DiagramLook, MOST_NODES, Node};
pub use group::{Art, Frame, Part};
pub use text::{Anchor, BREAK, Body, Flow, Paragraph, Run, Side, Style};

use ro_shapes::{Arrow, ArrowKind, Color, ColorChange, Fill, Geometry, Line, Look, Slot};

/// Английских метрических единиц в пункте.
pub const EMU: f64 = 12_700.0;
/// Полный оборот в единицах поворота.
pub const TURN: i64 = 21_600_000;

#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct Figure {
    pub geometry: Geometry,
    pub look: Look,
    /// Поворот по часовой стрелке в шестидесятитысячных долях градуса.
    pub rotation: i64,
    /// Отражение слева направо и сверху вниз.
    pub flips: (bool, bool),
    /// Линия или соединитель: текста внутри не бывает.
    pub is_line: bool,
    /// Надпись: фигура, которую создали ради текста.
    pub is_text_box: bool,
    pub body: Option<Body>,
}

impl Figure {
    /// Новая фигура с видом, который ей даёт Office. `size` — кегль в сотых
    /// долях пункта.
    pub fn new(geometry: Geometry, size: u32) -> Self {
        let accent = Color::theme(Slot::Accent1);
        let is_line = geometry.is_open();
        let look = Look {
            fill: match is_line {
                true => Fill::None,
                false => Fill::Solid(accent.clone()),
            },
            line: match is_line {
                true => Line::solid(accent, 19_050),
                false => Line::solid(accent.with(ColorChange::LightScale, 50_000), 12_700),
            },
            ..Look::default()
        };
        let style = Style {
            color: Some(Color::theme(Slot::Light1)),
            ..Style::sized(size)
        };
        let body = Body {
            paragraphs: vec![Paragraph::new(Side::Center, Vec::new(), style)],
            anchor: Anchor::Middle,
            ..Body::default()
        };
        Self {
            geometry,
            look,
            is_line,
            body: (!is_line).then_some(body),
            ..Self::default()
        }
    }

    pub fn arrow(size: u32) -> Self {
        let mut figure = Self::new(Geometry::preset("straightConnector1"), size);
        figure.look.line.tail = Some(Arrow::new(ArrowKind::Triangle));
        figure
    }

    /// Надпись на белом с тонкой рамкой.
    pub fn text_box(size: u32) -> Self {
        let style = Style {
            color: Some(Color::theme(Slot::Dark1)),
            ..Style::sized(size)
        };
        Self {
            geometry: Geometry::preset("rect"),
            look: Look {
                fill: Fill::Solid(Color::theme(Slot::Light1)),
                line: Line::solid(Color::theme(Slot::Dark1), 6_350),
                ..Look::default()
            },
            is_text_box: true,
            body: Some(Body {
                paragraphs: vec![Paragraph::new(Side::Start, Vec::new(), style)],
                ..Body::default()
            }),
            ..Self::default()
        }
    }

    pub fn text(&self) -> String {
        self.body.as_ref().map_or_else(String::new, Body::text)
    }

    /// Стоит ли фигура на боку. Её место на листе тогда занимает повёрнутая
    /// рамка.
    pub fn is_sideways(&self) -> bool {
        let quarter = (self.rotation.rem_euclid(TURN) + TURN / 8) / (TURN / 4);
        quarter % 2 == 1
    }

    /// Одинаковы ли фигуры для читателя. Толщина невидимой линии в файл не
    /// попадает.
    pub fn is_same(&self, other: &Self) -> bool {
        let line = |look: &Look| (!look.line.is_none()).then(|| look.line.clone());
        let (own, their) = (&self.look, &other.look);
        self.geometry == other.geometry
            && own.fill == their.fill
            && line(own) == line(their)
            && own.effects == their.effects
            && own.solid == their.solid
            && self.rotation.rem_euclid(TURN) == other.rotation.rem_euclid(TURN)
            && self.flips == other.flips
            && self.text() == other.text()
            && (self.body == other.body || self.text().is_empty())
    }
}
