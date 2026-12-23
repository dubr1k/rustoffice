//! Растры WMF. Растры устройства без палитры (`BitBlt` старых программ) не
//! поддержаны.

use super::{Player, point};
use crate::bitmap::{Mixing, Source, mixing, split};
use crate::drawing::Matrix;
use crate::reader::Reader;

/// Где в записи лежат части растра.
struct Layout {
    code: u32,
    /// Начало и размер источника, затем приёмника.
    source: Option<[usize; 2]>,
    size: usize,
    at: usize,
    bits: usize,
    is_from_bottom: bool,
}

impl Player {
    pub(super) fn blit(&mut self, kind: u16, record: Reader<'_>, is_bare: bool) -> Option<()> {
        let copy = 0x00CC_0020;
        let layout = match kind {
            0x061D => Layout {
                code: record.u32(0)?,
                source: None,
                size: 4,
                at: 8,
                bits: 0,
                is_from_bottom: false,
            },
            0x0940 => Layout {
                code: record.u32(0)?,
                source: Some([4, 8]),
                size: if is_bare { 10 } else { 8 },
                at: if is_bare { 14 } else { 12 },
                bits: 16,
                is_from_bottom: false,
            },
            0x0B41 => Layout {
                code: record.u32(0)?,
                source: Some([8, 4]),
                size: if is_bare { 14 } else { 12 },
                at: if is_bare { 18 } else { 16 },
                bits: 20,
                is_from_bottom: false,
            },
            0x0D33 => Layout {
                code: copy,
                source: Some([6, 10]),
                size: 10,
                at: 14,
                bits: 18,
                is_from_bottom: true,
            },
            0x0F43 => Layout {
                code: record.u32(0)?,
                source: Some([10, 6]),
                size: 14,
                at: 18,
                bits: 22,
                is_from_bottom: true,
            },
            _ => return None,
        };
        let ([width, height], [x, y]) = (point(record, layout.size)?, point(record, layout.at)?);
        let mixing: Option<Mixing> = mixing(layout.code);
        let picture = layout.source.filter(|_| !is_bare).zip(mixing);
        let Some(([from, size], mixing)) = picture else {
            let color = match layout.code {
                0x00F0_0021 => self.canvas.state.brush,
                0x0000_0042 => Some([0; 3]),
                0x00FF_0062 => Some([255; 3]),
                0x00AA_0029 => None,
                _ => return None,
            };
            if let Some(color) = color {
                let area = [[x, y], [x + width, y + height]];
                self.canvas.fill_area(area, color);
            }
            return Some(());
        };
        let source = Source {
            from: point(record, from)?,
            size: point(record, size)?,
            is_from_bottom: layout.is_from_bottom,
        };
        let parts = split(record.0.get(layout.bits..)?)?;
        let place = Matrix([width, 0.0, 0.0, height, x, y]);
        self.canvas.picture(place, parts, Some(source), mixing, 255);
        Some(())
    }
}
