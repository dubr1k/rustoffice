//! Место нарисованного на странице и его сдвиг.

use crate::{Area, Drawing, Item, Line, Matrix, Step};

impl Area {
    /// Наименьшая область вокруг точек. `None` — точек нет.
    pub fn around(points: impl IntoIterator<Item = [f32; 2]>) -> Option<Self> {
        points
            .into_iter()
            .fold(None, |known: Option<Self>, [x, y]| {
                let known = known.unwrap_or(Self {
                    left: x,
                    top: y,
                    right: x,
                    bottom: y,
                });
                Some(Self {
                    left: known.left.min(x),
                    top: known.top.min(y),
                    right: known.right.max(x),
                    bottom: known.bottom.max(y),
                })
            })
    }

    pub fn moved(self, x: f32, y: f32) -> Self {
        Self {
            left: self.left + x,
            top: self.top + y,
            right: self.right + x,
            bottom: self.bottom + y,
        }
    }

    /// Общая часть. Может оказаться пустой.
    pub fn overlap(self, other: Self) -> Self {
        Self {
            left: self.left.max(other.left),
            top: self.top.max(other.top),
            right: self.right.min(other.right),
            bottom: self.bottom.min(other.bottom),
        }
    }
}

/// Строка занимает место от верха прописных до низа выносных элементов.
fn line_area(line: &Line) -> Option<Area> {
    let ends = line.glyphs.iter().flat_map(|glyph| {
        let [x, y] = glyph.at;
        let (top, bottom) = (y - line.size * 0.8, y + line.size * 0.25);
        let right = x + glyph.advance;
        [[x, top], [right, top], [x, bottom], [right, bottom]]
    });
    Area::around(ends.map(|point| line.place.apply(point)))
}

fn ends(step: &Step) -> Vec<[f32; 2]> {
    match step {
        Step::Move(point) | Step::Line(point) => vec![*point],
        Step::Curve(points) => points.to_vec(),
        Step::Close => Vec::new(),
    }
}

fn shift(steps: &mut [Step], x: f32, y: f32) {
    let shifted = |[a, b]: [f32; 2]| [a + x, b + y];
    for step in steps {
        *step = match *step {
            Step::Move(point) => Step::Move(shifted(point)),
            Step::Line(point) => Step::Line(shifted(point)),
            Step::Curve(points) => Step::Curve(points.map(shifted)),
            Step::Close => Step::Close,
        };
    }
}

impl Item {
    /// Место рисунка целиком, даже если часть его не видна.
    fn whole(&self) -> Option<Area> {
        Some(match &self.drawing {
            Drawing::Line(line) => line_area(line)?,
            Drawing::Contour(contour) => {
                let half = contour.stroke.map_or(0.0, |stroke| stroke.width / 2.0);
                let own = Area::around(contour.steps.iter().flat_map(ends))?;
                Area {
                    left: own.left - half,
                    top: own.top - half,
                    right: own.right + half,
                    bottom: own.bottom + half,
                }
            }
            Drawing::Picture(picture) => {
                let corners = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]];
                Area::around(corners.map(|corner| picture.place.apply(corner)))?
            }
        })
    }

    /// Видимая область. `None` — рисовать нечего.
    pub fn area(&self) -> Option<Area> {
        let own = self.whole()?;
        let seen = self.clip.map_or(own, |clip| own.overlap(clip));
        (!seen.is_empty()).then_some(seen)
    }

    /// Стоит ли середина рисунка на видимой части страницы.
    pub fn is_on(&self, page: Area) -> bool {
        let seen = self.clip.map_or(page, |clip| page.overlap(clip));
        self.whole().is_some_and(|own| {
            let (x, y) = (own.left.midpoint(own.right), own.top.midpoint(own.bottom));
            seen.left <= x && x <= seen.right && seen.top <= y && y <= seen.bottom
        })
    }

    pub fn moved(&self, x: f32, y: f32) -> Self {
        let mut output = self.clone();
        output.clip = output.clip.map(|clip| clip.moved(x, y));
        let by = Matrix::shift(x, y);
        match &mut output.drawing {
            Drawing::Line(line) => line.place = by.after(line.place),
            Drawing::Contour(contour) => shift(&mut contour.steps, x, y),
            Drawing::Picture(picture) => {
                picture.place = by.after(picture.place);
                if let Some(cut) = &mut picture.cut {
                    shift(cut, x, y);
                }
            }
        }
        output
    }
}
