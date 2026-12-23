//! Линии, фигуры и собранные контуры.

use super::{Player, region};
use crate::arcs::{self, Closing};
use crate::canvas::{curves, polyline};
use crate::drawing::Step;
use crate::objects::Object;
use crate::reader::Reader;

impl Player {
    pub(super) fn outline(&mut self, kind: u32, record: Reader<'_>) -> Option<()> {
        match kind {
            // Те же фигуры с короткими числами.
            85..=92 => self.points(kind - 83, record, true),
            2..=8 => self.points(kind, record, false),
            56 => self.points(9, record, false),
            59..=64 | 66..=69 => self.path(kind, record),
            71..=74 => self.region(kind, record),
            _ => self.simple(kind, record),
        }
    }

    fn simple(&mut self, kind: u32, record: Reader<'_>) -> Option<()> {
        let is_clockwise = self.canvas.state.is_clockwise;
        let arc = |closing: Closing| {
            let rays = [record.point(24)?, record.point(32)?];
            Some(arcs::arc(record.area(8)?, rays, is_clockwise, closing))
        };
        match kind {
            15 => {
                let [x, y] = record.point(8)?;
                let area = [[x, y], [x + 1.0, y + 1.0]];
                self.canvas.fill_area(area, record.color(16)?);
            }
            27 => self.canvas.state.position = record.point(8)?,
            41 => {
                let (start, sweep) = (record.float(20)?, record.float(24)?);
                let steps = arcs::angle_arc(record.point(8)?, record.long(16)?, start, sweep);
                self.canvas.extend(joined(steps));
            }
            42 => self.canvas.figure(arcs::ellipse(record.area(8)?)),
            43 => self.canvas.figure(arcs::rectangle(record.area(8)?)),
            44 => {
                let steps = arcs::round_rectangle(record.area(8)?, record.point(24)?);
                self.canvas.figure(steps);
            }
            45 => self.canvas.line(arc(Closing::Open)?),
            46 => self.canvas.figure(arc(Closing::Chord)?),
            47 => self.canvas.figure(arc(Closing::Pie)?),
            54 => self.canvas.extend(vec![Step::Line(record.point(8)?)]),
            55 => self.canvas.extend(joined(arc(Closing::Open)?)),
            57 => self.canvas.state.is_clockwise = record.u32(8)? == 2,
            _ => return None,
        }
        Some(())
    }

    /// Фигуры по точкам: 2 — кривые, 3 — многоугольник, 4 — ломаная, 5 и 6 —
    /// продолжения, 7 и 8 — наборы, 9 — смесь.
    fn points(&mut self, kind: u32, record: Reader<'_>, is_small: bool) -> Option<()> {
        let count = record.index(24)?;
        match kind {
            2 => {
                let points = points(record, 28, count, is_small)?;
                let (first, rest) = points.split_first()?;
                let mut steps = vec![Step::Move(*first)];
                steps.extend(curves(rest));
                self.canvas.line(steps);
            }
            3 => {
                let points = points(record, 28, count, is_small)?;
                self.canvas.figure(polyline(&points, true));
            }
            4 => {
                let points = points(record, 28, count, is_small)?;
                self.canvas.line(polyline(&points, false));
            }
            5 => {
                let points = points(record, 28, count, is_small)?;
                self.canvas.extend(curves(&points));
            }
            6 => {
                let points = points(record, 28, count, is_small)?;
                self.canvas
                    .extend(points.into_iter().map(Step::Line).collect());
            }
            7 | 8 => {
                let whole = record.index(28)?;
                let counts = record.part(32, count.checked_mul(4)?)?;
                let start = 32 + counts.len();
                let points = points(record, start, whole, is_small)?;
                let mut rest = points.as_slice();
                let mut steps = Vec::new();
                for count in counts.as_chunks::<4>().0 {
                    let count = usize::try_from(u32::from_le_bytes(*count)).ok()?;
                    let (part, next) = rest.split_at_checked(count)?;
                    steps.extend(polyline(part, kind == 8));
                    rest = next;
                }
                match kind {
                    8 => self.canvas.figure(steps),
                    _ => self.canvas.line(steps),
                }
            }
            _ => self.mixed(record, count, is_small)?,
        }
        Some(())
    }

    fn mixed(&mut self, record: Reader<'_>, count: usize, is_small: bool) -> Option<()> {
        let points = points(record, 28, count, is_small)?;
        let start = 28 + count * if is_small { 4 } else { 8 };
        let kinds = record.part(start, count)?;
        let mut steps = Vec::new();
        let mut index = 0;
        while let (Some(point), Some(kind)) = (points.get(index), kinds.get(index)) {
            let mut last = *kind;
            match kind & 6 {
                6 => steps.push(Step::Move(*point)),
                4 => {
                    let part = points.get(index..index + 3)?;
                    steps.extend(curves(part));
                    index += 2;
                    last = *kinds.get(index)?;
                }
                _ => steps.push(Step::Line(*point)),
            }
            if last & 1 != 0 {
                steps.push(Step::Close);
            }
            index += 1;
        }
        self.canvas.extend(steps);
        Some(())
    }

    fn path(&mut self, kind: u32, record: Reader<'_>) -> Option<()> {
        match kind {
            59 => self.canvas.begin_path(),
            60 => self.canvas.end_path(),
            61 => self.canvas.close_path(),
            62 => self.canvas.draw_path(true, false),
            63 => self.canvas.draw_path(true, true),
            64 => self.canvas.draw_path(false, true),
            67 => {
                let steps = self.canvas.take_path();
                let mode = record.u32(8)?;
                if !matches!(mode, 1 | 5) {
                    return None;
                }
                if mode == 5 {
                    self.canvas.clip_none();
                }
                self.canvas.clip_path(steps);
            }
            68 => drop(self.canvas.take_path()),
            _ => return None,
        }
        Some(())
    }

    /// Заливка областей. Рамка и обращение цвета не поддержаны.
    fn region(&mut self, kind: u32, record: Reader<'_>) -> Option<()> {
        let (at, color) = match kind {
            71 => match self.objects.get(record.index(28)?)?.clone()? {
                Object::Brush(color) => (32, color),
                _ => return None,
            },
            74 => (28, self.canvas.state.brush),
            _ => return None,
        };
        let steps = region(record, at)?.into_iter().flat_map(arcs::rectangle);
        if let Some(color) = color {
            self.canvas.fill_outline(steps.collect(), color);
        }
        Some(())
    }
}

/// Дуга, к которой от текущей точки идёт отрезок.
fn joined(mut steps: Vec<Step>) -> Vec<Step> {
    if let Some(Step::Move(to)) = steps.first().copied()
        && let Some(first) = steps.first_mut()
    {
        *first = Step::Line(to);
    }
    steps
}

fn points(record: Reader<'_>, at: usize, count: usize, is_small: bool) -> Option<Vec<[f64; 2]>> {
    let size = if is_small { 4 } else { 8 };
    let bytes = record.part(at, count.checked_mul(size)?)?;
    let points = bytes.chunks_exact(size).map(|bytes| match is_small {
        true => Reader(bytes).small_point(0),
        false => Reader(bytes).point(0),
    });
    points.collect()
}
