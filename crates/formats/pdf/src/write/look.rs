//! Рисунки пометок, у которых есть своё содержимое: черты, штрихи и надпись.

use std::fmt::Write as _;

use hayro_interpret::kurbo::{Affine, Point as Place};
use ro_lettering::Path;
use ro_pdf::{Annotation, Frame, Ink, Lines, Point, Rect, TextBox, curve};

use crate::syntax::Entries;

/// Имя надписи начинается с этих слов. По нему видно, что её рисунок можно
/// построить заново.
pub(crate) const OWN_TEXT: &str = "RustOffice text ";
/// Штрихи пера, для которых известен способ сглаживания InkList.
pub(crate) const OWN_INK: &str = "RustOffice ink ";

/// Перевод точек страницы в координаты файла.
pub(super) struct Paper {
    back: Affine,
}

impl Paper {
    pub fn new(place: Affine) -> Self {
        Self {
            back: place.inverse(),
        }
    }

    fn place(&self, point: Point) -> Place {
        self.back * Place::new(f64::from(point.x), f64::from(point.y))
    }

    pub fn pair(&self, point: Point) -> String {
        let place = self.place(point);
        format!("{:.3} {:.3}", place.x, place.y)
    }

    /// Длина одного пункта страницы в файле.
    pub fn unit(&self) -> f64 {
        let zero = self.place(Point { x: 0.0, y: 0.0 });
        self.place(Point { x: 1.0, y: 0.0 }).distance(zero)
    }

    /// Рамка области в координатах файла.
    pub fn frame(&self, rect: &Rect) -> String {
        let one = self.place(Point {
            x: rect.x,
            y: rect.y,
        });
        let two = self.place(Point {
            x: rect.right(),
            y: rect.bottom(),
        });
        let (x0, x1) = (one.x.min(two.x), one.x.max(two.x));
        let (y0, y1) = (one.y.min(two.y), one.y.max(two.y));
        format!("[{x0:.3} {y0:.3} {x1:.3} {y1:.3}]")
    }

    /// Строка контурами букв. `start` — начало базовой линии в осях рамки.
    pub fn letters(
        &self,
        frame: &Frame,
        start: (f32, f32),
        text: &str,
        size: f32,
        output: &mut String,
    ) {
        let pair = |(x, y): (f32, f32)| self.pair(frame.point(start.0 + x, start.1 + y));
        for part in ro_lettering::outline(text, size) {
            let _ = match part {
                Path::Move(to) => write!(output, " {} m", pair(to)),
                Path::Line(to) => write!(output, " {} l", pair(to)),
                Path::Curve(one, two, to) => {
                    write!(output, " {} {} {} c", pair(one), pair(two), pair(to))
                }
                Path::Close => write!(output, " h"),
            };
        }
        // Каждая строка заливается отдельно, чтобы путь не рос без предела.
        output.push_str(" f");
    }

    /// Поворот строки против часовой стрелки в градусах, кратный 90.
    fn angle(&self, frame: &Frame) -> i64 {
        let way = self.place(frame.point(1.0, 0.0)) - self.place(frame.point(0.0, 0.0));
        let quarters = way.y.atan2(way.x) / std::f64::consts::FRAC_PI_2;
        (quarters.round() as i64).rem_euclid(4) * 90
    }
}

/// Углы участков в том порядке, которого ждут программы просмотра: верхние,
/// затем нижние.
pub(super) fn quads(paper: &Paper, lines: &Lines) -> String {
    let areas = lines.areas.iter().map(|area| {
        let frame = Frame::new(area, lines.turns);
        let (width, height) = (frame.width, frame.height);
        let corners = [(0.0, 0.0), (width, 0.0), (0.0, height), (width, height)];
        corners
            .map(|(x, y)| paper.pair(frame.point(x, y)))
            .join(" ")
    });
    format!("[{}]", areas.collect::<Vec<_>>().join(" "))
}

/// Черта под строкой или посередине неё.
pub(super) fn strips(paper: &Paper, lines: &Lines, is_under: bool, color: &str) -> String {
    let mut output = format!("{color} RG");
    for area in &lines.areas {
        let strip = lines.strip(area, is_under);
        let width = f64::from(strip.width) * paper.unit();
        let (from, to) = (paper.pair(strip.from), paper.pair(strip.to));
        let _ = write!(output, " {width:.3} w {from} m {to} l S");
    }
    output
}

pub(super) fn ink(paper: &Paper, ink: &Ink, color: &str, entries: &mut Entries) -> String {
    let width = f64::from(ink.width) * paper.unit();
    let strokes = ink.strokes.iter().map(|stroke| {
        let points = stroke.iter().map(|point| paper.pair(*point));
        format!("[{}]", points.collect::<Vec<_>>().join(" "))
    });
    let strokes: Vec<String> = strokes.collect();
    entries.set("InkList", format!("[{}]", strokes.join(" ")));
    entries.set("BS", format!("<</W {width:.3}>>"));
    let mut output = format!("{color} RG {width:.3} w 1 J 1 j");
    for stroke in &ink.strokes {
        let Some(first) = stroke.first() else {
            continue;
        };
        let first = paper.pair(*first);
        let _ = write!(output, " {first} m");
        if stroke.len() == 1 {
            // Отрезок нулевой длины с круглыми концами — точка.
            let _ = write!(output, " {first} l");
        }
        for [one, two, to] in curve(stroke) {
            let (one, two, to) = (paper.pair(one), paper.pair(two), paper.pair(to));
            let _ = write!(output, " {one} {two} {to} c");
        }
        output.push_str(" S");
    }
    output
}

/// Надпись контурами букв: стандартные шрифты PDF не содержат кириллицы.
pub(super) fn text(
    paper: &Paper,
    annotation: &Annotation,
    text: &TextBox,
    color: &str,
    entries: &mut Entries,
) -> String {
    let frame = Frame::new(&annotation.rect, text.turns);
    let size = f64::from(text.size) * paper.unit();
    // Строку оформления программы разбирают побайтно, UTF-16 здесь нельзя.
    entries.set("DA", format!("({color} rg /Helv {size:.3} Tf)"));
    entries.set("BS", "<</W 0>>");
    entries.set("IT", "/FreeTextTypeWriter");
    let angle = paper.angle(&frame);
    if angle != 0 {
        entries.set("Rotate", angle.to_string());
    }
    let mut output = format!("{color} rg");
    for line in text.lines(&annotation.contents, frame.width) {
        paper.letters(&frame, (line.x, line.y), &line.text, text.size, &mut output);
    }
    output
}
