//! Шрифты и надписи WMF.

use super::{Player, point};
use crate::canvas::Line;
use crate::letters;
use crate::objects::Font;
use crate::reader::Reader;

const OPAQUE: u16 = 2;
const CLIPPED: u16 = 4;

pub(super) fn font(record: Reader<'_>) -> Option<Font> {
    let is_on = |at: usize| record.byte(at).map(|byte| byte != 0);
    let charset = record.byte(13)?;
    Some(Font {
        family: letters::name(record.0.get(18..)?, charset),
        height: record.short(0)?,
        angle: record.short(4)? / 10.0,
        is_bold: record.short(8)? >= 600.0,
        is_italic: is_on(10)?,
        is_underlined: is_on(11)?,
        is_struck: is_on(12)?,
        charset,
    })
}

impl Player {
    pub(super) fn text(&mut self, kind: u16, record: Reader<'_>) -> Option<()> {
        // Строка дополняется до чётной длины.
        let whole = |count: usize| count + count % 2;
        if kind == 0x0521 {
            let count = usize::from(record.u16(0)?);
            let text = self.canvas.narrow(record.part(2, count)?);
            self.canvas.text(Line {
                at: point(record, 2 + whole(count))?,
                text,
                steps: None,
            });
            return Some(());
        }
        let (count, options) = (usize::from(record.u16(4)?), record.u16(6)?);
        let (area, start) = match options & (OPAQUE | CLIPPED) {
            0 => (None, 8),
            _ => (Some([record.small_point(8)?, record.small_point(12)?]), 16),
        };
        if let Some(area) = area.filter(|_| options & OPAQUE != 0) {
            let color = self.canvas.state.back_color;
            self.canvas.fill_area(area, color);
        }
        let text = self.canvas.narrow(record.part(start, count)?);
        let steps = record.part(start + whole(count), count * 2);
        let steps = steps.map(|bytes| {
            let steps = bytes.as_chunks::<2>().0.iter();
            steps
                .map(|step| f64::from(i16::from_le_bytes(*step)))
                .collect()
        });
        let line = Line {
            at: point(record, 0)?,
            text,
            steps,
        };
        let clip = area.filter(|_| options & CLIPPED != 0);
        self.canvas.text_within(line, clip);
        Some(())
    }
}
