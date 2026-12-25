//! Содержимое новых пометок: участки строк, штрихи пера и надпись.

use crate::{Picture, Point, Rect};

/// Поле между рамкой надписи и буквами.
const PAD: f32 = 2.0;

/// Чем пометка отличается от простой области.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub enum Body {
    /// Хватает области и цвета. Прочитанную пометку рисует сама страница.
    #[default]
    Plain,
    Picture(Picture),
    Lines(Lines),
    Ink(Ink),
    /// Надпись. Есть и у прочитанной, если её можно нарисовать заново без
    /// потерь.
    Text(TextBox),
}

impl Body {
    /// Поворачивает вместе со страницей высоты `height`.
    pub(crate) fn turn(&mut self, height: f32) {
        match self {
            Self::Plain => {}
            Self::Picture(picture) => picture.turn(),
            Self::Lines(lines) => {
                for area in &mut lines.areas {
                    *area = area.turned(height);
                }
                lines.turns = (lines.turns + 1) % 4;
            }
            Self::Ink(ink) => {
                for point in ink.strokes.iter_mut().flatten() {
                    (point.x, point.y) = (height - point.y, point.x);
                }
            }
            Self::Text(text) => text.turns = (text.turns + 1) % 4,
        }
    }
}

/// Части строк под чертой. Черта идёт вдоль строки и после поворота страницы.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Lines {
    pub areas: Vec<Rect>,
    /// Четверти поворота страницы с тех пор, как черту провели.
    pub turns: u8,
}

/// Одна черта: концы и толщина.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Strip {
    pub from: Point,
    pub to: Point,
    pub width: f32,
}

impl Lines {
    /// Черта участка: под строкой или по её середине.
    pub fn strip(&self, area: &Rect, is_under: bool) -> Strip {
        let frame = Frame::new(area, self.turns);
        let width = (frame.height * 0.07).max(0.5);
        let y = match is_under {
            true => frame.height - width,
            false => frame.height * 0.55,
        };
        Strip {
            from: frame.point(0.0, y),
            to: frame.point(frame.width, y),
            width,
        }
    }
}

/// Вид надписи. Сам текст хранит пометка.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TextBox {
    /// Исходное число только у автоматически пронумерованных колонтитулов.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_number: Option<u32>,
    pub size: f32,
    /// Четверти поворота текста по часовой стрелке.
    pub turns: u8,
}

/// Прямоугольник со своими осями: повёрнутая вместе со страницей область.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    origin: Point,
    /// Направления строки и следующей строки.
    along: (f32, f32),
    down: (f32, f32),
    pub width: f32,
    pub height: f32,
}

impl Frame {
    pub fn new(rect: &Rect, turns: u8) -> Self {
        let (origin, along) = match turns % 4 {
            0 => ((rect.x, rect.y), (1.0, 0.0)),
            1 => ((rect.right(), rect.y), (0.0, 1.0)),
            2 => ((rect.right(), rect.bottom()), (-1.0, 0.0)),
            _ => ((rect.x, rect.bottom()), (0.0, -1.0)),
        };
        let (width, height) = match turns % 2 {
            0 => (rect.width, rect.height),
            _ => (rect.height, rect.width),
        };
        Self {
            origin: Point {
                x: origin.0,
                y: origin.1,
            },
            along,
            down: (-along.1, along.0),
            width,
            height,
        }
    }

    /// Место на странице по расстояниям от начала вдоль осей.
    pub fn point(&self, x: f32, y: f32) -> Point {
        Point {
            x: self.origin.x + self.along.0 * x + self.down.0 * y,
            y: self.origin.y + self.along.1 * x + self.down.1 * y,
        }
    }
}

/// Строка надписи и начало её базовой линии в осях рамки.
#[derive(Debug, Clone, PartialEq)]
pub struct TextLine {
    pub text: String,
    pub x: f32,
    pub y: f32,
}

impl TextBox {
    /// Размер рамки однострочной надписи с отступами.
    pub(crate) fn single_line(&self, text: &str) -> (f32, f32) {
        let width = ro_lettering::width(text, self.size).ceil();
        let height = ro_lettering::line_height(self.size);
        (width + 2.0 * PAD, height + 2.0 * PAD)
    }

    /// Строки текста в рамке этой ширины.
    pub fn lines(&self, text: &str, width: f32) -> Vec<TextLine> {
        let lines = ro_lettering::wrap(text, width - 2.0 * PAD, self.size);
        let step = ro_lettering::line_height(self.size);
        let first = PAD + ro_lettering::baseline(self.size);
        let place = |(at, text)| TextLine {
            text,
            x: PAD,
            y: first + at as f32 * step,
        };
        lines.into_iter().enumerate().map(place).collect()
    }

    /// Высота, при которой текст виден целиком.
    pub(crate) fn height(&self, text: &str, width: f32) -> f32 {
        let count = self.lines(text, width).len();
        count as f32 * ro_lettering::line_height(self.size) + 2.0 * PAD
    }
}

/// Линии, проведённые пером.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Ink {
    pub strokes: Vec<Vec<Point>>,
    /// Толщина в пунктах.
    pub width: f32,
    /// Непрозрачность штрихов в целых процентах. Старые рисунки полностью непрозрачны.
    #[serde(default = "Ink::opaque")]
    pub opacity: u8,
}

impl Ink {
    fn opaque() -> u8 {
        100
    }

    /// Больше точек одна пометка не хранит.
    pub const MAX_POINTS: usize = 50_000;

    /// Одна линия без лишних точек: указатель сообщает их чаще, чем нужно.
    pub fn stroke(points: &[Point], width: f32) -> Self {
        Self {
            strokes: vec![simplified(points)],
            width,
            opacity: Self::opaque(),
        }
    }

    pub(crate) fn count(&self) -> usize {
        self.strokes.iter().map(Vec::len).sum()
    }

    /// Поле между линиями и краем их области.
    pub(crate) fn pad(&self) -> f32 {
        self.width / 2.0 + 1.0
    }

    /// Область линий вместе с их толщиной.
    pub fn bounds(&self) -> Option<Rect> {
        let curves = self.strokes.iter().flat_map(|stroke| curve(stroke));
        let points = curves.flatten();
        let points = points.chain(self.strokes.iter().flatten().copied());
        let all = points.map(|point| Rect::new(point.x, point.y, 0.0, 0.0));
        let area = all.reduce(|all, point| all.union(&point))?;
        let pad = self.pad();
        Some(Rect::new(
            area.x - pad,
            area.y - pad,
            area.width + 2.0 * pad,
            area.height + 2.0 * pad,
        ))
    }
}

/// Плавная линия через точки: две направляющие и конец каждого отрезка.
pub fn curve(stroke: &[Point]) -> Vec<[Point; 3]> {
    let at = |index: usize| stroke[index.min(stroke.len() - 1)];
    let shifted = |point: Point, from: Point, to: Point, share: f32| Point {
        x: point.x + (to.x - from.x) * share,
        y: point.y + (to.y - from.y) * share,
    };
    let pairs = 1..stroke.len();
    pairs
        .map(|end| {
            let (from, to) = (at(end - 1), at(end));
            let (before, after) = (at(end.saturating_sub(2)), at(end + 1));
            [
                shifted(from, before, to, 1.0 / 6.0),
                shifted(to, after, from, 1.0 / 6.0),
                to,
            ]
        })
        .collect()
}

/// Убирает точки, без которых линия сдвинется меньше чем на долю пункта.
fn simplified(points: &[Point]) -> Vec<Point> {
    const SHIFT: f32 = 0.25;
    let Some(last) = points.len().checked_sub(1) else {
        return Vec::new();
    };
    let mut is_kept = vec![false; points.len()];
    (is_kept[0], is_kept[last]) = (true, true);
    let mut parts = vec![(0, last)];
    while let Some((from, to)) = parts.pop() {
        let inner = from + 1..to;
        let far = inner.map(|at| (at, distance(points[at], points[from], points[to])));
        if let Some((at, shift)) = far.max_by(|a, b| a.1.total_cmp(&b.1))
            && shift > SHIFT
        {
            is_kept[at] = true;
            parts.extend([(from, at), (at, to)]);
        }
    }
    let kept = points.iter().zip(is_kept).filter(|(_, is_kept)| *is_kept);
    let mut output: Vec<Point> = kept.map(|(point, _)| *point).collect();
    output.dedup();
    output
}

/// Расстояние от точки до отрезка.
fn distance(point: Point, from: Point, to: Point) -> f32 {
    let (x, y) = (to.x - from.x, to.y - from.y);
    let length = x * x + y * y;
    let share = match length > 0.0 {
        true => ((point.x - from.x) * x + (point.y - from.y) * y) / length,
        false => 0.0,
    };
    let share = share.clamp(0.0, 1.0);
    f32::hypot(point.x - from.x - x * share, point.y - from.y - y * share)
}
