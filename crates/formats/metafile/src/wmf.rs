//! Проигрывание WMF по MS-WMF. Параметры записаны с последнего.

mod blit;
mod text;

use crate::arcs::{self, Closing};
use crate::bitmap;
use crate::canvas::{Align, Area, Canvas, polyline};
use crate::drawing::{Drawing, Matrix, Step};
use crate::objects::{Object, Pen, brush};
use crate::reader::Reader;

const PLACEABLE: u32 = 0x9AC6_CDD7;
/// Сторона рисунка без указанного размера, в пунктах.
const DEFAULT_SIDE: f64 = 400.0;
const MAX_OBJECTS: usize = 65_536;

struct Player {
    canvas: Canvas,
    objects: Vec<Option<Object>>,
    /// Размер рисунка в пунктах. `None`, пока неизвестен.
    size: Option<[f64; 2]>,
}

pub(crate) fn read(bytes: &[u8]) -> Option<Drawing> {
    let reader = Reader(bytes);
    let mut start = 0;
    let mut canvas = Canvas::default();
    let mut size = None;
    if reader.u32(0)? == PLACEABLE {
        let (from, to) = (reader.small_point(6)?, reader.small_point(10)?);
        let inch = match reader.u16(14)? {
            0 => 1440.0,
            inch => f64::from(inch),
        };
        let sides = [to[0] - from[0], to[1] - from[1]];
        if sides.contains(&0.0) {
            return None;
        }
        canvas.state.window = [from, sides];
        size = Some(sides.map(|side| side.abs() * 72.0 / inch));
        start = 22;
    }
    let header = Reader(bytes.get(start..)?);
    let is_known = matches!(header.u16(0)?, 1 | 2)
        && header.u16(2)? == 9
        && matches!(header.u16(4)?, 0x100 | 0x300);
    if !is_known {
        return None;
    }
    let mut player = Player {
        canvas,
        objects: Vec::new(),
        size,
    };
    player.axes();
    let mut at = start + 18;
    while let Some(words) = reader.index(at) {
        let length = words.checked_mul(2)?;
        let Some(record) = reader.part(at, length).filter(|_| words >= 3) else {
            player.canvas.miss();
            break;
        };
        let kind = Reader(record).u16(4)?;
        if kind == 0 || player.canvas.is_full() {
            break;
        }
        let is_bare = words == usize::from(kind >> 8) + 3;
        if player.play(kind, Reader(&record[6..]), is_bare).is_none() {
            player.canvas.miss();
        }
        at += length;
    }
    let size = player.size?;
    Some(player.canvas.finish((size[0], size[1])))
}

/// Точка, у которой первой записана ордината.
fn point(record: Reader<'_>, at: usize) -> Option<[f64; 2]> {
    Some([record.short(at + 2)?, record.short(at)?])
}

/// Прямоугольник: сначала нижний правый угол.
fn area(record: Reader<'_>, at: usize) -> Option<Area> {
    Some([point(record, at + 4)?, point(record, at)?])
}

fn points(record: Reader<'_>, at: usize, count: usize) -> Option<Vec<[f64; 2]>> {
    let bytes = record.part(at, count.checked_mul(4)?)?;
    let points = bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|bytes| Reader(bytes).small_point(0));
    points.collect()
}

impl Player {
    /// `None` — запись не разобрана.
    fn play(&mut self, kind: u16, record: Reader<'_>, is_bare: bool) -> Option<()> {
        match kind {
            // Палитры, подсказки печати, вложенные данные и область вывода:
            // рисунок всегда растягивается на свою рамку.
            0x0035 | 0x0037 | 0x0103 | 0x0105 | 0x0107 | 0x0108 | 0x0139 | 0x0149 | 0x020A
            | 0x020D | 0x020E | 0x0211 | 0x0231 | 0x0234 | 0x0412 | 0x0626 => Some(()),
            0x00F7 | 0x0142 | 0x01F0 | 0x01F9 | 0x012D | 0x02FA | 0x02FB | 0x02FC | 0x06FF => {
                self.object(kind, record)
            }
            0x061D | 0x0922 | 0x0940 | 0x0B23 | 0x0B41 | 0x0D33 | 0x0F43 => {
                self.blit(kind, record, is_bare)
            }
            0x0521 | 0x0A32 => self.text(kind, record),
            0x001E | 0x0102 | 0x0104 | 0x0106 | 0x0127 | 0x012E | 0x0201 | 0x0209 | 0x020B
            | 0x020C | 0x020F | 0x0410 | 0x0416 | 0x012C => self.change(kind, record),
            _ => self.outline(kind, record),
        }
    }

    /// Окно рисунка растягивается на всю рамку.
    fn axes(&mut self) {
        let [from, sides] = self.canvas.state.window;
        if sides.contains(&0.0) {
            return;
        }
        let size = self.size.unwrap_or_else(|| {
            let most = sides[0].abs().max(sides[1].abs());
            sides.map(|side| side.abs() / most * DEFAULT_SIDE)
        });
        let scale = [size[0] / sides[0], size[1] / sides[1]];
        let shift = |axis: usize| -from[axis] * scale[axis];
        self.canvas.state.page = Matrix([scale[0], 0.0, 0.0, scale[1], shift(0), shift(1)]);
    }

    fn change(&mut self, kind: u16, record: Reader<'_>) -> Option<()> {
        let state = &mut self.canvas.state;
        match kind {
            0x001E => self.canvas.save(),
            0x0127 => self.canvas.restore(i32::from(record.i16(0)?)),
            0x0102 => state.is_opaque = record.u16(0)? != 1,
            0x0104 => {
                let mode = record.u16(0)?;
                state.is_silent = mode == 11;
                if !matches!(mode, 11 | 13) {
                    self.canvas.miss();
                }
            }
            0x0106 => state.is_winding = record.u16(0)? == 2,
            0x012E => state.align = Align(u32::from(record.u16(0)?)),
            0x0201 => state.back_color = record.color(0)?,
            0x0209 => state.text_color = record.color(0)?,
            0x0416 => self.canvas.clip_area(area(record, 0)?),
            // Область без описания снимает границы, прочие не поддержаны.
            0x012C => {
                self.canvas.clip_none();
                return None;
            }
            _ => {
                match kind {
                    0x020B => state.window[0] = point(record, 0)?,
                    0x020C => {
                        state.window[1] = point(record, 0)?;
                        self.guess();
                    }
                    0x020F => {
                        let [x, y] = point(record, 0)?;
                        let from = &mut state.window[0];
                        *from = [from[0] + x, from[1] + y];
                    }
                    _ => {
                        let (by, times) = (point(record, 0)?, point(record, 2)?);
                        // Порядок: делитель и множитель Y, затем X.
                        let (by_y, y, by_x, x) =
                            (by[1], times[1], record.short(4)?, record.short(6)?);
                        if by_x == 0.0 || by_y == 0.0 {
                            return None;
                        }
                        let sides = &mut state.window[1];
                        *sides = [sides[0] * x / by_x, sides[1] * y / by_y];
                    }
                }
                self.axes();
            }
        }
        Some(())
    }

    /// Размер рисунка без рамки задаёт первое окно.
    fn guess(&mut self) {
        let sides = self.canvas.state.window[1];
        if self.size.is_none() && !sides.contains(&0.0) {
            let most = sides[0].abs().max(sides[1].abs());
            self.size = Some(sides.map(|side| side.abs() / most * DEFAULT_SIDE));
        }
    }

    fn object(&mut self, kind: u16, record: Reader<'_>) -> Option<()> {
        let object = match kind {
            0x012D => {
                let index = usize::from(record.u16(0)?);
                let object = self.objects.get(index)?.clone()?;
                self.canvas.select(&object);
                return Some(());
            }
            0x01F0 => {
                *self.objects.get_mut(usize::from(record.u16(0)?))? = None;
                return Some(());
            }
            0x02FA => {
                let (style, color) = (u32::from(record.u16(0)?), record.color(6)?);
                Object::Pen(Pen::new(style, record.short(2)?, color))
            }
            0x02FB => Object::Font(text::font(record)?),
            0x02FC => {
                let (object, is_rough) = brush(u32::from(record.u16(0)?), record.color(2)?);
                if is_rough {
                    self.canvas.miss();
                }
                object
            }
            0x0142 => {
                // Узор заменяется его средним цветом.
                self.canvas.miss();
                let parts = record.0.get(4..).and_then(bitmap::split);
                let color = parts.and_then(|(header, bits)| bitmap::average(header, bits));
                Object::Brush(color)
            }
            0x01F9 => {
                self.canvas.miss();
                Object::Brush(None)
            }
            _ => Object::Other,
        };
        // Новый объект занимает первое свободное место.
        let free = self.objects.iter().position(Option::is_none);
        let index = free.unwrap_or(self.objects.len());
        if index >= MAX_OBJECTS {
            return None;
        }
        if index == self.objects.len() {
            self.objects.push(None);
        }
        *self.objects.get_mut(index)? = Some(object);
        Some(())
    }

    fn outline(&mut self, kind: u16, record: Reader<'_>) -> Option<()> {
        let arc = |closing: Closing| {
            // Сначала конец дуги, потом начало.
            let rays = [point(record, 4)?, point(record, 0)?];
            Some(arcs::arc(area(record, 8)?, rays, false, closing))
        };
        match kind {
            0x0213 => self.canvas.extend(vec![Step::Line(point(record, 0)?)]),
            0x0214 => self.canvas.state.position = point(record, 0)?,
            0x0324 | 0x0325 => {
                let points = points(record, 2, usize::from(record.u16(0)?))?;
                match kind {
                    0x0324 => self.canvas.figure(polyline(&points, true)),
                    _ => self.canvas.line(polyline(&points, false)),
                }
            }
            0x0538 => {
                let count = usize::from(record.u16(0)?);
                let mut at = 2 + count * 2;
                let mut steps = Vec::new();
                for index in 0..count {
                    let count = usize::from(record.u16(2 + index * 2)?);
                    steps.extend(polyline(&points(record, at, count)?, true));
                    at += count * 4;
                }
                self.canvas.figure(steps);
            }
            0x0418 => self.canvas.figure(arcs::ellipse(area(record, 0)?)),
            0x041B => self.canvas.figure(arcs::rectangle(area(record, 0)?)),
            0x061C => {
                let steps = arcs::round_rectangle(area(record, 4)?, point(record, 0)?);
                self.canvas.figure(steps);
            }
            0x041F => {
                let [x, y] = point(record, 4)?;
                let area = [[x, y], [x + 1.0, y + 1.0]];
                self.canvas.fill_area(area, record.color(0)?);
            }
            0x0817 => self.canvas.line(arc(Closing::Open)?),
            0x081A => self.canvas.figure(arc(Closing::Pie)?),
            0x0830 => self.canvas.figure(arc(Closing::Chord)?),
            _ => return None,
        }
        Some(())
    }
}
