//! Записи, которые меняют состояние: оси, объекты, цвета и границы.

use super::{Player, region};
use crate::arcs;
use crate::bitmap;
use crate::canvas::{Align, placed};
use crate::drawing::Matrix;
use crate::objects::{Font, Object, Pen, brush, stock};
use crate::reader::Reader;

/// Признак стандартного объекта в номере.
const STOCK: u32 = 0x8000_0000;

impl Player {
    pub(super) fn change(&mut self, kind: u32, record: Reader<'_>) -> Option<()> {
        match kind {
            9..=12 | 17 | 31 | 32 => self.axes(kind, record)?,
            18 => self.canvas.state.is_opaque = record.u32(8)? != 1,
            19 => self.canvas.state.is_winding = record.u32(8)? == 2,
            20 => {
                let mode = record.u32(8)?;
                self.canvas.state.is_silent = mode == 11;
                if !matches!(mode, 11 | 13) {
                    self.canvas.miss();
                }
            }
            22 => self.canvas.state.align = Align(record.u32(8)?),
            24 => self.canvas.state.text_color = record.color(8)?,
            25 => self.canvas.state.back_color = record.color(8)?,
            30 => self.canvas.clip_area(record.area(8)?),
            33 => self.canvas.save(),
            34 => self.canvas.restore(record.long(8)? as i32),
            35 => self.canvas.state.world = matrix(record, 8)?,
            36 => self.modify(record)?,
            37..=40 | 93..=95 => self.object(kind, record)?,
            75 => self.clip_region(record)?,
            _ => return None,
        }
        Some(())
    }

    fn axes(&mut self, kind: u32, record: Reader<'_>) -> Option<()> {
        let state = &mut self.canvas.state;
        match kind {
            9 => state.window[1] = record.point(8)?,
            10 => state.window[0] = record.point(8)?,
            11 => state.viewport[1] = record.point(8)?,
            12 => state.viewport[0] = record.point(8)?,
            17 => state.mode = record.u32(8)?,
            _ => {
                let ([x, by_x], [y, by_y]) = (record.point(8)?, record.point(16)?);
                if by_x == 0.0 || by_y == 0.0 {
                    return None;
                }
                let area = match kind {
                    31 => &mut state.viewport,
                    _ => &mut state.window,
                };
                area[1] = [area[1][0] * x / by_x, area[1][1] * y / by_y];
            }
        }
        let scale = self.scale();
        let state = &mut self.canvas.state;
        let ([x, y], [left, top]) = (state.window[0], state.viewport[0]);
        let page = Matrix([
            scale[0],
            0.0,
            0.0,
            scale[1],
            left - x * scale[0],
            top - y * scale[1],
        ]);
        state.page = self.device.after(page);
        Some(())
    }

    /// Точек устройства в единице страницы.
    fn scale(&self) -> [f64; 2] {
        let state = &self.canvas.state;
        // Размер единицы в миллиметрах, ось Y вверх.
        let fixed = |unit: f64| [self.density[0] * unit, -self.density[1] * unit];
        match state.mode {
            2 => fixed(0.1),
            3 => fixed(0.01),
            4 => fixed(0.254),
            5 => fixed(0.0254),
            6 => fixed(25.4 / 1440.0),
            7 | 8 => {
                let ratio = |axis: usize| match state.window[1][axis] {
                    0.0 => 1.0,
                    window => state.viewport[1][axis] / window,
                };
                let (x, y) = (ratio(0), ratio(1));
                if state.mode == 8 {
                    return [x, y];
                }
                // Одинаковый масштаб осей в миллиметрах.
                let physical = [x / self.density[0], y / self.density[1]];
                let least = physical[0].abs().min(physical[1].abs());
                [
                    least.copysign(x) * self.density[0],
                    least.copysign(y) * self.density[1],
                ]
            }
            _ => [1.0, 1.0],
        }
    }

    fn modify(&mut self, record: Reader<'_>) -> Option<()> {
        let world = self.canvas.state.world;
        self.canvas.state.world = match record.u32(32)? {
            1 => Matrix::ONE,
            2 => world.after(matrix(record, 8)?),
            3 => matrix(record, 8)?.after(world),
            4 => matrix(record, 8)?,
            _ => return None,
        };
        Some(())
    }

    fn object(&mut self, kind: u32, record: Reader<'_>) -> Option<()> {
        let index = record.index(8)?;
        match kind {
            37 => {
                let number = record.u32(8)?;
                let object = match number & STOCK {
                    0 => self.objects.get(index)?.clone()?,
                    // Палитра и неизвестные номера ничего не меняют.
                    _ => stock(number & !STOCK).unwrap_or(Object::Other),
                };
                self.canvas.select(&object);
            }
            38 => {
                let pen = Pen::new(record.u32(12)?, record.long(16)?, record.color(24)?);
                self.keep(index, Object::Pen(pen))?;
            }
            39 => {
                let (object, is_rough) = brush(record.u32(12)?, record.color(16)?);
                if is_rough {
                    self.canvas.miss();
                }
                self.keep(index, object)?;
            }
            40 => *self.objects.get_mut(index)? = None,
            95 => {
                let object = self.wide_pen(record)?;
                self.keep(index, object)?;
            }
            _ => {
                // Узор заменяется его средним цветом.
                self.canvas.miss();
                let part = |at: usize| record.part(record.index(at)?, record.index(at + 4)?);
                let color = bitmap::average(part(16)?, part(24)?);
                self.keep(index, Object::Brush(color))?;
            }
        }
        Some(())
    }

    fn wide_pen(&mut self, record: Reader<'_>) -> Option<Object> {
        let (style, brush) = (record.u32(28)?, record.u32(36)?);
        let is_geometric = style & 0x1_0000 != 0;
        let width = match is_geometric {
            true => record.long(32)?,
            false => 0.0,
        };
        if brush == 1 {
            return Some(Object::Pen(None));
        }
        let mut style = style;
        if style & 0xF == 7 {
            // Свои штрихи: ближайший из обычных видов.
            self.canvas.miss();
            style = (style & !0xF) | if record.u32(48)? > 2 { 3 } else { 1 };
        }
        Some(Object::Pen(Pen::new(style, width, record.color(40)?)))
    }

    /// Область записана в точках устройства.
    fn clip_region(&mut self, record: Reader<'_>) -> Option<()> {
        let mode = record.u32(12)?;
        if record.u32(8)? == 0 {
            self.canvas.clip_none();
            return (mode == 5).then_some(());
        }
        if !matches!(mode, 1 | 5) {
            return None;
        }
        let areas = region(record, 16)?;
        let steps = areas.into_iter().flat_map(arcs::rectangle).collect();
        if mode == 5 {
            self.canvas.clip_none();
        }
        self.canvas.clip_path(placed(self.device, steps));
        Some(())
    }
}

pub(super) fn matrix(record: Reader<'_>, at: usize) -> Option<Matrix> {
    let mut parts = [0.0; 6];
    for (index, part) in parts.iter_mut().enumerate() {
        *part = record.float(at + index * 4)?;
    }
    Some(Matrix(parts))
}

/// Описание шрифта LOGFONTW.
pub(super) fn font(record: Reader<'_>, at: usize) -> Option<Font> {
    let is_on = |shift: usize| record.byte(at + shift).map(|byte| byte != 0);
    let name = record.part(at + 28, 64)?.as_chunks::<2>().0.iter();
    let name = name.map(|pair| u16::from_le_bytes(*pair));
    let name: Vec<u16> = name.take_while(|unit| *unit != 0).collect();
    Some(Font {
        family: String::from_utf16_lossy(&name),
        height: record.long(at)?,
        angle: record.long(at + 8)? / 10.0,
        is_bold: record.long(at + 16)? >= 600.0,
        is_italic: is_on(20)?,
        is_underlined: is_on(21)?,
        is_struck: is_on(22)?,
        charset: record.byte(at + 23)?,
    })
}
