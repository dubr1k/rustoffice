//! Заливка и рамка ячейки.

use ro_codecs::bytes::{Bytes, Put};

use crate::color::Color;
use crate::record::bits;
use crate::xml::{Element, Tag, number, word};

/// Узоры заливки по номерам записи.
pub const PATTERNS: &[&str] = &[
    "none",
    "solid",
    "mediumGray",
    "darkGray",
    "lightGray",
    "darkHorizontal",
    "darkVertical",
    "darkDown",
    "darkUp",
    "darkGrid",
    "darkTrellis",
    "lightHorizontal",
    "lightVertical",
    "lightDown",
    "lightUp",
    "lightGrid",
    "lightTrellis",
    "gray125",
    "gray0625",
];

/// Градиент записан вместо номера узора.
const GRADIENT: u32 = 0x28;

/// Линии рамки по номерам записи.
pub const LINES: &[&str] = &[
    "none",
    "thin",
    "medium",
    "dashed",
    "dotted",
    "thick",
    "double",
    "hair",
    "mediumDashed",
    "dashDot",
    "mediumDashDot",
    "dashDotDot",
    "mediumDashDotDot",
    "slantDashDot",
];

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Gradient {
    pub is_path: bool,
    pub degree: f64,
    /// Внутренний прямоугольник: слева, справа, сверху, снизу.
    pub inner: [f64; 4],
    pub stops: Vec<(f64, Option<Color>)>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Fill {
    pub pattern: Option<u32>,
    pub fore: Option<Color>,
    pub back: Option<Color>,
    pub gradient: Option<Gradient>,
}

impl Gradient {
    pub fn read(input: &mut Bytes) -> Option<Self> {
        let is_path = input.u32()? != 0;
        let degree = input.f64()?;
        let inner = [input.f64()?, input.f64()?, input.f64()?, input.f64()?];
        Some(Self {
            is_path,
            degree,
            inner,
            stops: Vec::new(),
        })
    }

    pub fn put(&self, output: &mut Vec<u8>) {
        output.put_u32(u32::from(self.is_path));
        output.put_f64(self.degree);
        for side in self.inner {
            output.put_f64(side);
        }
    }

    fn write(&self, output: &mut String) {
        let side = |value: f64| (value != 0.0).then(|| number(value));
        let [left, right, top, bottom] = self.inner;
        let mut content = String::new();
        for (position, color) in &self.stops {
            let mut inside = String::new();
            if let Some(color) = color {
                color.write("color", &mut inside);
            }
            Tag::new("stop")
                .with("position", number(*position))
                .around(&inside, &mut content);
        }
        Tag::new("gradientFill")
            .maybe("type", self.is_path.then_some("path"))
            .maybe("degree", side(self.degree))
            .maybe("left", side(left))
            .maybe("right", side(right))
            .maybe("top", side(top))
            .maybe("bottom", side(bottom))
            .around(&content, output);
    }

    fn of(element: Element) -> Self {
        let value = |name: &str| element.number(name).unwrap_or(0.0);
        Self {
            is_path: element.attribute("type").as_deref() == Some("path"),
            degree: value("degree"),
            inner: [value("left"), value("right"), value("top"), value("bottom")],
            stops: element
                .all("stop")
                .map(|stop| {
                    let color = stop.child("color").and_then(Color::of);
                    (stop.number("position").unwrap_or(0.0), color)
                })
                .collect(),
        }
    }
}

impl Fill {
    pub fn read(mut input: Bytes) -> Option<Self> {
        let pattern = input.u32()?;
        let fore = Color::read(&mut input)?;
        let back = Color::read(&mut input)?;
        if pattern != GRADIENT {
            return Some(Self {
                pattern: Some(pattern),
                fore,
                back,
                gradient: None,
            });
        }
        let mut gradient = Gradient::read(&mut input)?;
        for _ in 0..input.u32()? {
            let color = Color::read(&mut input)?;
            gradient.stops.push((input.f64()?, color));
        }
        Some(Self {
            gradient: Some(gradient),
            ..Self::default()
        })
    }

    pub fn data(&self) -> Vec<u8> {
        let mut output = Vec::new();
        let is_gradient = self.gradient.is_some();
        output.put_u32(if is_gradient {
            GRADIENT
        } else {
            self.pattern.unwrap_or(0)
        });
        Color::put(self.fore, &mut output);
        Color::put(self.back, &mut output);
        let plain = Gradient::default();
        let gradient = self.gradient.as_ref().unwrap_or(&plain);
        gradient.put(&mut output);
        output.put_u32(gradient.stops.len() as u32);
        for (position, color) in &gradient.stops {
            Color::put(*color, &mut output);
            output.put_f64(*position);
        }
        output
    }

    pub fn write(&self, output: &mut String) {
        let mut content = String::new();
        if let Some(gradient) = &self.gradient {
            gradient.write(&mut content);
        } else {
            let mut colors = String::new();
            // В обычной заливке без цвета тег цвета только мешает.
            if let Some(color) = self.fore.filter(|_| self.pattern != Some(0)) {
                color.write("fgColor", &mut colors);
            }
            if let Some(color) = self.back.filter(|_| self.pattern != Some(0)) {
                color.write("bgColor", &mut colors);
            }
            let pattern = self
                .pattern
                .map(|index| word(PATTERNS, index).unwrap_or("solid"));
            Tag::new("patternFill")
                .maybe("patternType", pattern)
                .around(&colors, &mut content);
        }
        Tag::new("fill").around(&content, output);
    }

    pub fn of(element: Element) -> Self {
        if let Some(gradient) = element.child("gradientFill") {
            return Self {
                gradient: Some(Gradient::of(gradient)),
                ..Self::default()
            };
        }
        let Some(pattern) = element.child("patternFill") else {
            return Self::default();
        };
        Self {
            pattern: pattern.choice("patternType", PATTERNS),
            fore: pattern.child("fgColor").and_then(Color::of),
            back: pattern.child("bgColor").and_then(Color::of),
            gradient: None,
        }
    }
}

/// Одна линия: номер вида и цвет.
pub type Line = (u32, Option<Color>);

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Border {
    pub down: Option<bool>,
    pub up: Option<bool>,
    pub top: Option<Line>,
    pub bottom: Option<Line>,
    pub left: Option<Line>,
    pub right: Option<Line>,
    pub diagonal: Option<Line>,
    /// Линии внутри области. Бывают только в условном оформлении.
    pub vertical: Option<Line>,
    pub horizontal: Option<Line>,
}

impl Border {
    pub fn read(mut input: Bytes) -> Option<Self> {
        let flags = input.u8()?;
        let mut line = || {
            let kind = u32::from(input.u8()?);
            input.skip(1)?;
            Some((kind, Color::read(&mut input)?))
        };
        Some(Self {
            down: (flags & 1 != 0).then_some(true),
            up: (flags & 2 != 0).then_some(true),
            top: line(),
            bottom: line(),
            left: line(),
            right: line(),
            diagonal: line(),
            ..Self::default()
        })
    }

    pub fn data(&self) -> Vec<u8> {
        let mut output = Vec::new();
        let flags = [self.down == Some(true), self.up == Some(true)];
        output.put_u8(bits(&flags) as u8);
        for line in [self.top, self.bottom, self.left, self.right, self.diagonal] {
            let (kind, color) = line.unwrap_or((0, None));
            output.put(&[kind as u8, 0]);
            Color::put(color, &mut output);
        }
        output
    }

    /// `is_whole` — рамка ячейки: в ней названы все четыре стороны.
    pub fn write(&self, is_whole: bool, output: &mut String) {
        let mut content = String::new();
        let mut line = |name: &'static str, line: Option<Line>, is_required: bool| {
            let Some((kind, color)) = line else {
                if is_required {
                    Tag::new(name).empty(&mut content);
                }
                return;
            };
            let mut inside = String::new();
            if let Some(color) = color.filter(|_| kind != 0) {
                color.write("color", &mut inside);
            }
            Tag::new(name)
                .maybe("style", word(LINES, kind).filter(|_| kind != 0))
                .around(&inside, &mut content);
        };
        line("left", self.left, is_whole);
        line("right", self.right, is_whole);
        line("top", self.top, is_whole);
        line("bottom", self.bottom, is_whole);
        line("diagonal", self.diagonal, is_whole);
        line("vertical", self.vertical, false);
        line("horizontal", self.horizontal, false);
        Tag::new("border")
            .on("diagonalUp", self.up == Some(true))
            .on("diagonalDown", self.down == Some(true))
            .around(&content, output);
    }

    pub fn of(element: Element) -> Self {
        let line = |name: &'static str| {
            let side = element.child(name)?;
            let color = side.child("color").and_then(Color::of);
            Some((side.choice("style", LINES).unwrap_or(0), color))
        };
        let flag = |name: &str| element.flag(name, false).then_some(true);
        Self {
            down: flag("diagonalDown"),
            up: flag("diagonalUp"),
            top: line("top"),
            bottom: line("bottom"),
            left: line("left").or_else(|| line("start")),
            right: line("right").or_else(|| line("end")),
            diagonal: line("diagonal"),
            vertical: line("vertical"),
            horizontal: line("horizontal"),
        }
    }
}
