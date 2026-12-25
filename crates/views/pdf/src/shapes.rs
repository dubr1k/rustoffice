//! Фигуры в выделенной области. Одна фигура — один обычный рисунок Ink.

use ro_pdf::{Ink, PdfSession, Point, Rect};

use crate::{Drawn, Pen};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Figure {
    Oval,
    Arrow,
    Line,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    #[default]
    Right,
    DownRight,
    Down,
    DownLeft,
    Left,
    UpLeft,
    Up,
    UpRight,
}

impl Direction {
    /// Диагонали идут по углам выделения, независимо от его пропорций.
    fn signs(self) -> (f32, f32) {
        match self {
            Self::Right => (1., 0.),
            Self::DownRight => (1., 1.),
            Self::Down => (0., 1.),
            Self::DownLeft => (-1., 1.),
            Self::Left => (-1., 0.),
            Self::UpLeft => (-1., -1.),
            Self::Up => (0., -1.),
            Self::UpRight => (1., -1.),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unavailable {
    NoSelection,
    Protected,
}

#[derive(Debug)]
pub struct Area {
    page: usize,
    region: Rect,
}

impl Area {
    /// Само содержимое страницы в пометку не копируем. Поверх пометок
    /// удаления и непрозрачных для редактора областей ничего не добавляем.
    pub fn selected(session: &PdfSession) -> Result<Self, Unavailable> {
        let selection = session.selection();
        let model = session.model();
        if model.read_only.is_some() || selection.extent != 0 {
            return Err(Unavailable::NoSelection);
        }
        let page = model
            .pages
            .get(selection.page)
            .ok_or(Unavailable::NoSelection)?;
        let region = selection
            .region
            .filter(Rect::is_finite)
            .and_then(|r| page.bounds().intersection(&r))
            .filter(|r| r.width > 0. && r.height > 0.)
            .ok_or(Unavailable::NoSelection)?;
        if page.may_hide_data(&region) {
            return Err(Unavailable::Protected);
        }
        Ok(Self {
            page: selection.page,
            region,
        })
    }

    /// Возвращает None, если для выбранной толщины мало места.
    pub fn draw(&self, pen: &Pen, figure: Figure, direction: Direction) -> Option<Drawn> {
        let width = pen.width;
        if !(0.25..=40.).contains(&width) {
            return None;
        }
        // Внутри рамки остаётся запас под круглые концы и поля Ink.
        let w = self.region.width - width - 2.5;
        let h = self.region.height - width - 2.5;
        if w <= 0. || h <= 0. {
            return None;
        }
        let center = Point {
            x: self.region.x + self.region.width / 2.,
            y: self.region.y + self.region.height / 2.,
        };
        let strokes = match figure {
            Figure::Oval => {
                if w.min(h) <= width {
                    return None;
                }
                let points = (0..=64).map(|i| {
                    let angle = std::f32::consts::TAU * ((i % 64) as f32 / 64.);
                    let (s, c) = angle.sin_cos();
                    Point {
                        x: center.x + c * w / 2.,
                        y: center.y + s * h / 2.,
                    }
                });
                vec![points.collect()]
            }
            Figure::Line | Figure::Arrow => {
                let (sx, sy) = direction.signs();
                let (x, y) = (sx * w / 2., sy * h / 2.);
                let a = Point {
                    x: center.x - x,
                    y: center.y - y,
                };
                let b = Point {
                    x: center.x + x,
                    y: center.y + y,
                };
                if x.hypot(y) < width {
                    return None;
                }
                if figure == Figure::Arrow {
                    arrow(a, b, w, h, width)?
                } else {
                    vec![vec![a, b]]
                }
            }
        };
        let ink = Ink {
            strokes,
            width,
            opacity: pen.opacity,
        };
        let bounds = ink.bounds()?;
        if !bounds.is_finite()
            || bounds.x < self.region.x
            || bounds.y < self.region.y
            || bounds.right() > self.region.right()
            || bounds.bottom() > self.region.bottom()
        {
            return None;
        }
        Some(Drawn {
            page: self.page,
            ink,
            color: pen.color,
            is_more: false,
        })
    }
}

/// Две стороны наконечника рисуем отдельно. Сглаживание пера иначе
/// скруглит остриё. На вытянутой диагонали вписываем весь рисунок в рамку.
fn arrow(a: Point, b: Point, w: f32, h: f32, width: f32) -> Option<Vec<Vec<Point>>> {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let len = dx.hypot(dy);
    if len < width * 5. {
        return None;
    }
    let (ux, uy) = (dx / len, dy / len);
    let head = (8. + 1.8 * width).min(len * 0.36);
    let span = (head * 0.5).min(w.min(h) * 0.5);
    let wing = |side: f32| Point {
        x: b.x - head * ux - side * span * uy,
        y: b.y - head * uy + side * span * ux,
    };
    let (left, right) = (wing(-1.), wing(1.));
    let frame = Rect::from_corners(a, b).union(&Rect::from_corners(left, right));
    let scale = (w / frame.width).min(h / frame.height).min(1.);
    if span * scale < width * 0.8 {
        return None;
    }
    let fit = |p: Point| Point {
        x: (a.x + b.x) * 0.5 + (p.x - frame.x - frame.width * 0.5) * scale,
        y: (a.y + b.y) * 0.5 + (p.y - frame.y - frame.height * 0.5) * scale,
    };
    let tip = fit(b);
    Some(vec![
        vec![fit(a), tip],
        vec![tip, fit(left)],
        vec![tip, fit(right)],
    ])
}
