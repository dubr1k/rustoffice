//! Группа: фигуры на общем месте. Меняется и двигается целиком.

use ro_i18n::Phrase;

use crate::{Diagram, DiagramLook, Figure, FigureChange, TURN};

const GROUP: Phrase = Phrase::new(
    "группу можно двигать, растягивать и удалять, но не менять по частям",
    "a group can be moved, resized and deleted, but its parts cannot be changed",
);

/// Место внутри группы в любых единицах, до поворота самой фигуры.
#[derive(Debug, Clone, Copy, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct Frame {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Frame {
    fn center(&self) -> (f64, f64) {
        (self.x + self.width / 2.0, self.y + self.height / 2.0)
    }

    /// Место в пространстве `space`, перенесённое на рамку `self`.
    pub fn place(&self, space: &Self, own: &Self) -> Self {
        let scale = |size: f64, whole: f64| if whole > 0.0 { size / whole } else { 1.0 };
        let across = scale(self.width, space.width);
        let down = scale(self.height, space.height);
        Self {
            x: self.x + (own.x - space.x) * across,
            y: self.y + (own.y - space.y) * down,
            width: own.width * across,
            height: own.height * down,
        }
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Part {
    /// Место в долях рамки группы.
    pub frame: Frame,
    pub figure: Figure,
}

/// Допуск места в долях группы: файл хранит целые единицы.
const CLOSE: f64 = 1e-3;

impl Part {
    /// Одинаковы ли части для читателя.
    fn is_same(&self, other: &Self) -> bool {
        let (a, b) = (&self.frame, &other.frame);
        let pairs = [
            (a.x, b.x),
            (a.y, b.y),
            (a.width, b.width),
            (a.height, b.height),
        ];
        pairs.iter().all(|(a, b)| (a - b).abs() < CLOSE) && self.figure.is_same(&other.figure)
    }

    /// Поворачивает и отражает часть вместе с группой `whole`.
    pub fn turn(&mut self, whole: &Frame, rotation: i64, flips: (bool, bool)) {
        let ((x, y), (cx, cy)) = (self.frame.center(), whole.center());
        let (mut dx, mut dy) = (x - cx, y - cy);
        let figure = &mut self.figure;
        for (is_on, delta, own) in [
            (flips.0, &mut dx, &mut figure.flips.0),
            (flips.1, &mut dy, &mut figure.flips.1),
        ] {
            if is_on {
                *delta = -*delta;
                *own = !*own;
                figure.rotation = -figure.rotation;
            }
        }
        let angle = (rotation as f64 / TURN as f64) * std::f64::consts::TAU;
        let (sin, cos) = angle.sin_cos();
        let (x, y) = (cx + dx * cos - dy * sin, cy + dx * sin + dy * cos);
        self.frame.x = x - self.frame.width / 2.0;
        self.frame.y = y - self.frame.height / 2.0;
        figure.rotation = (figure.rotation + rotation).rem_euclid(TURN);
    }
}

/// Что стоит на месте объекта.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Art {
    Figure(Box<Figure>),
    Group(Vec<Part>),
    Diagram(Box<Diagram>),
}

impl From<Figure> for Art {
    fn from(figure: Figure) -> Self {
        Self::Figure(Box::new(figure))
    }
}

impl From<Diagram> for Art {
    fn from(diagram: Diagram) -> Self {
        Self::Diagram(Box::new(diagram))
    }
}

impl Art {
    pub fn figure(&self) -> Option<&Figure> {
        match self {
            Self::Figure(own) => Some(own),
            Self::Group(_) | Self::Diagram(_) => None,
        }
    }

    pub fn diagram(&self) -> Option<&Diagram> {
        match self {
            Self::Diagram(own) => Some(own),
            Self::Figure(_) | Self::Group(_) => None,
        }
    }

    /// Можно ли набирать текст на месте: у линий и групп его не меняют.
    pub fn is_writable(&self) -> bool {
        match self {
            Self::Figure(own) => !own.is_line,
            Self::Diagram(_) => true,
            Self::Group(_) => false,
        }
    }

    /// Пустая надпись или схема: после вставки в ней сразу набирают текст.
    pub fn awaits_text(&self) -> bool {
        match self {
            Self::Figure(own) => own.is_text_box && own.text().is_empty(),
            Self::Diagram(own) => own.nodes.iter().all(|node| node.text.is_empty()),
            Self::Group(_) => false,
        }
    }

    /// Объект после правки. При ошибке прежний остаётся как есть.
    pub fn changed(&self, change: &FigureChange) -> Result<Self, Phrase> {
        match self {
            Self::Figure(own) => own.changed(change).map(Self::from),
            Self::Diagram(own) => own.changed(change).map(Self::from),
            Self::Group(_) => Err(GROUP),
        }
    }

    /// Одинаковы ли объекты для читателя.
    pub fn is_same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Figure(a), Self::Figure(b)) => a.is_same(b),
            (Self::Diagram(a), Self::Diagram(b)) => a.is_same(b),
            (Self::Group(a), Self::Group(b)) => {
                a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.is_same(b))
            }
            _ => false,
        }
    }

    pub fn text(&self) -> String {
        match self {
            Self::Figure(own) => own.text(),
            Self::Group(parts) => {
                let all = parts.iter().map(|part| part.figure.text());
                let all: Vec<String> = all.filter(|text| !text.is_empty()).collect();
                all.join("\n")
            }
            Self::Diagram(own) => own.outline(),
        }
    }

    /// Стоит ли рамка объекта на боку. Группа уже развёрнута по частям.
    pub fn is_sideways(&self) -> bool {
        self.figure().is_some_and(Figure::is_sideways)
    }

    /// Фигуры объекта, у которых бывают свои изображения. Созданная здесь
    /// схема обходится без них.
    pub fn figures(&self) -> Vec<&Figure> {
        match self {
            Self::Figure(own) => vec![own],
            Self::Group(parts) => parts.iter().map(|part| &part.figure).collect(),
            Self::Diagram(own) => match &own.look {
                DiagramLook::Drawn(parts) => parts.iter().map(|part| &part.figure).collect(),
                DiagramLook::Own { .. } => Vec::new(),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_group_turns_its_parts_around_the_common_middle() {
        let whole = Frame {
            width: 100.0,
            height: 100.0,
            ..Frame::default()
        };
        let mut part = Part {
            frame: Frame {
                x: 80.0,
                y: 40.0,
                width: 20.0,
                height: 20.0,
            },
            figure: Figure::default(),
        };
        part.turn(&whole, TURN / 4, (false, false));
        assert!((part.frame.x - 40.0).abs() < 1e-9 && (part.frame.y - 80.0).abs() < 1e-9);
        assert_eq!(part.figure.rotation, TURN / 4);
    }
}
