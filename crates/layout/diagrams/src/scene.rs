//! Фигуры диаграммы с их местами.

use ro_diagrams::{End, NodeShape, Stroke};

pub type Point = (f32, f32);

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub fn around((x, y): Point, (width, height): (f32, f32)) -> Self {
        Self {
            left: x - width / 2.0,
            top: y - height / 2.0,
            width,
            height,
        }
    }

    pub fn right(&self) -> f32 {
        self.left + self.width
    }

    pub fn bottom(&self) -> f32 {
        self.top + self.height
    }

    pub fn center(&self) -> Point {
        (self.left + self.width / 2.0, self.top + self.height / 2.0)
    }

    pub fn grown(&self, by: f32) -> Self {
        Self {
            left: self.left - by,
            top: self.top - by,
            width: self.width + 2.0 * by,
            height: self.height + 2.0 * by,
        }
    }

    pub fn union(&self, other: &Self) -> Self {
        let (left, top) = (self.left.min(other.left), self.top.min(other.top));
        Self {
            left,
            top,
            width: self.right().max(other.right()) - left,
            height: self.bottom().max(other.bottom()) - top,
        }
    }
}

/// Контур фигуры.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Outline {
    Node(NodeShape),
    /// Заметка, рамка группы и человек в диаграмме последовательности.
    Note,
    Frame,
    Person,
}

/// Чем закрашена фигура. Цвета выбирает окно под свою тему.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Paint {
    Node,
    Group,
    Note,
    /// Подложка подписи поверх линии.
    Paper,
    /// Доля круга с этим номером.
    Series(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Anchor {
    Center,
    Left,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    Shape {
        outline: Outline,
        rect: Rect,
        paint: Paint,
    },
    /// Ломаная с концами. Порядок точек — от начала к концу связи.
    Line {
        points: Vec<Point>,
        stroke: Stroke,
        tail: End,
        head: End,
    },
    /// Подпись. Место — середина или середина левого края.
    Text {
        text: String,
        at: Point,
        anchor: Anchor,
        is_bold: bool,
        /// Закрывает линию под собой.
        is_covering: bool,
    },
    /// Доля круга. Углы в радианах от верхней точки по часовой стрелке.
    Sector {
        center: Point,
        radius: f32,
        from: f32,
        to: f32,
        index: usize,
    },
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Scene {
    pub width: f32,
    pub height: f32,
    pub items: Vec<Item>,
}

impl Item {
    pub fn text(text: impl Into<String>, at: Point) -> Self {
        Self::Text {
            text: text.into(),
            at,
            anchor: Anchor::Center,
            is_bold: false,
            is_covering: false,
        }
    }

    fn shift(&mut self, (x, y): Point) {
        let moved = |point: &mut Point| *point = (point.0 + x, point.1 + y);
        match self {
            Self::Shape { rect, .. } => (rect.left, rect.top) = (rect.left + x, rect.top + y),
            Self::Line { points, .. } => points.iter_mut().for_each(moved),
            Self::Text { at, .. } => moved(at),
            Self::Sector { center, .. } => moved(center),
        }
    }
}

impl Scene {
    /// Сдвигает фигуры так, чтобы `area` начиналась в нуле.
    pub fn within(mut items: Vec<Item>, area: Rect) -> Self {
        for item in &mut items {
            item.shift((-area.left, -area.top));
        }
        Self {
            width: area.width,
            height: area.height,
            items,
        }
    }
}
