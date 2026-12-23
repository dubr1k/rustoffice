//! Контуры букв одной строки.

use skrifa::{DrawMemory, PathSink, ScalerFont};

use crate::{LOADED, advance, glyph};

/// Часть контура. Квадратичные кривые шрифта уже переведены в кубические:
/// других в PDF нет.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Path {
    Move((f32, f32)),
    Line((f32, f32)),
    Curve((f32, f32), (f32, f32), (f32, f32)),
    Close,
}

struct Pen {
    path: Vec<Path>,
    /// Начало буквы и размер единицы шрифта.
    x: f32,
    unit: f32,
    last: (f32, f32),
}

impl Pen {
    fn place(&self, x: f32, y: f32) -> (f32, f32) {
        (self.x + x * self.unit, -y * self.unit)
    }
}

impl PathSink for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.last = self.place(x, y);
        self.path.push(Path::Move(self.last));
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.last = self.place(x, y);
        self.path.push(Path::Line(self.last));
    }

    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        let (from, middle, to) = (self.last, self.place(cx0, cy0), self.place(x, y));
        let near = |end: (f32, f32)| {
            let part = |end: f32, middle: f32| end + (middle - end) * 2.0 / 3.0;
            (part(end.0, middle.0), part(end.1, middle.1))
        };
        self.path.push(Path::Curve(near(from), near(to), to));
        self.last = to;
    }

    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        self.last = self.place(x, y);
        let (one, two) = (self.place(cx0, cy0), self.place(cx1, cy1));
        self.path.push(Path::Curve(one, two, self.last));
    }

    fn close(&mut self) {
        self.path.push(Path::Close);
    }
}

/// Контуры строки. Начало координат — на базовой линии у левого края.
pub fn outline(line: &str, size: f32) -> Vec<Path> {
    let Some(font) = LOADED.as_ref() else {
        return Vec::new();
    };
    let scaler = ScalerFont::unhinted(font.clone(), None);
    let mut pen = Pen {
        path: Vec::new(),
        x: 0.0,
        unit: size / f32::from(font.units_per_em()),
        last: (0.0, 0.0),
    };
    for symbol in line.chars() {
        if let Some(shape) = glyph(symbol).and_then(|glyph| scaler.outline(glyph)) {
            let known = pen.path.len();
            if shape.draw(DrawMemory::Scratch, &mut pen).is_err() {
                pen.path.truncate(known);
            }
        }
        pen.x += advance(symbol, size);
    }
    pen.path
}
