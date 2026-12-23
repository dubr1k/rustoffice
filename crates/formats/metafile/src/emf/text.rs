//! Шрифты и надписи.

use super::Player;
use super::state::font;
use crate::canvas::{Area, Line};
use crate::objects::Object;
use crate::reader::Reader;

const OPAQUE: u32 = 2;
const CLIPPED: u32 = 4;
const GLYPHS: u32 = 0x10;
const NO_AREA: u32 = 0x100;
const NARROW: u32 = 0x200;
/// После шага по горизонтали записан шаг по вертикали.
const PAIRS: u32 = 0x2000;

impl Player {
    pub(super) fn text(&mut self, kind: u32, record: Reader<'_>) -> Option<()> {
        match kind {
            82 => {
                let font = font(record, 12)?;
                self.keep(record.index(8)?, Object::Font(font))
            }
            83 => self.string(record, 36, true),
            84 => self.string(record, 36, false),
            96 | 97 => {
                let count = record.index(36)?;
                for index in 0..count.min(record.0.len() / 40) {
                    self.string(record, 40 + index * 40, kind == 96)?;
                }
                Some(())
            }
            _ => self.small(record),
        }
    }

    /// Надпись с описанием EMRTEXT в `at`.
    fn string(&mut self, record: Reader<'_>, at: usize, is_narrow: bool) -> Option<()> {
        let (count, options) = (record.index(at + 8)?, record.u32(at + 16)?);
        let start = record.index(at + 12)?;
        let pairs = if options & PAIRS == 0 { 4 } else { 8 };
        let steps = record.index(at + 36).filter(|start| *start != 0);
        let steps = steps.and_then(|start| record.part(start, count.checked_mul(pairs)?));
        let steps = steps.map(|bytes| {
            let steps = bytes.chunks_exact(pairs);
            steps.filter_map(|bytes| Reader(bytes).long(0)).collect()
        });
        let line = Line {
            at: record.point(at)?,
            text: String::new(),
            steps,
        };
        let size = if is_narrow { 1 } else { 2 };
        let bytes = match count {
            0 => &[],
            _ => record.part(start, count.checked_mul(size)?)?,
        };
        let area = record.area(at + 20)?;
        self.write(line, bytes, is_narrow, options, Some(area))
    }

    fn small(&mut self, record: Reader<'_>) -> Option<()> {
        let (count, options) = (record.index(16)?, record.u32(20)?);
        let (area, start) = match options & NO_AREA {
            0 => (Some(record.area(36)?), 52),
            _ => (None, 36),
        };
        let is_narrow = options & NARROW != 0;
        let size = if is_narrow { 1 } else { 2 };
        let line = Line {
            at: record.point(8)?,
            text: String::new(),
            steps: None,
        };
        let bytes = record.part(start, count.checked_mul(size)?)?;
        self.write(line, bytes, is_narrow, options, area)
    }

    fn write(
        &mut self,
        mut line: Line,
        bytes: &[u8],
        is_narrow: bool,
        options: u32,
        area: Option<Area>,
    ) -> Option<()> {
        let area = area.filter(|[from, to]| from[0] != to[0] && from[1] != to[1]);
        if let Some(area) = area.filter(|_| options & OPAQUE != 0) {
            let color = self.canvas.state.back_color;
            self.canvas.fill_area(area, color);
        }
        if bytes.is_empty() {
            return Some(());
        }
        if options & GLYPHS != 0 {
            // Номера символов конкретного файла шрифта без него не прочитать.
            return None;
        }
        if is_narrow {
            line.text = self.canvas.narrow(bytes);
        } else {
            let units = bytes.as_chunks::<2>().0.iter();
            let units: Vec<u16> = units.map(|pair| u16::from_le_bytes(*pair)).collect();
            (line.text, line.steps) = self.canvas.wide(&units, line.steps);
        }
        let clip = area.filter(|_| options & CLIPPED != 0);
        self.canvas.text_within(line, clip);
        Some(())
    }
}
