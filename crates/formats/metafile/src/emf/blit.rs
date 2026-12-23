//! Растры и переходы цвета.

use super::Player;
use super::state::matrix;
use crate::bitmap::{Mixing, Source, mixing};
use crate::drawing::{Matrix, Pixels};
use crate::reader::Reader;

/// Точек в полосе перехода.
const SHADES: u32 = 256;

/// Прямоугольник по началу и размеру.
fn frame([x, y]: [f64; 2], [width, height]: [f64; 2]) -> Matrix {
    Matrix([width, 0.0, 0.0, height, x, y])
}

/// Заголовок и точки растра. `at` — место четырёх чисел: смещений и длин.
fn parts(record: Reader<'_>, at: usize) -> Option<(&[u8], &[u8])> {
    let part = |at: usize| record.part(record.index(at)?, record.index(at + 4)?);
    Some((part(at)?, part(at + 8)?))
}

impl Player {
    pub(super) fn blit(&mut self, kind: u32, record: Reader<'_>) -> Option<()> {
        match kind {
            76..=78 => {
                let code = record.u32(40)?;
                let size = match kind {
                    77 => record.point(100)?,
                    _ => record.point(32)?,
                };
                if kind == 78 {
                    self.canvas.miss();
                }
                match mixing(code).filter(|_| record.u32(88) != Some(0)) {
                    Some(mixing) => self.stretch(record, 84, size, mixing, 255)?,
                    None => self.pattern(record, code)?,
                }
            }
            79 => {
                let [one, two, three] = [record.point(24)?, record.point(32)?, record.point(40)?];
                let place = Matrix([
                    two[0] - one[0],
                    two[1] - one[1],
                    three[0] - one[0],
                    three[1] - one[1],
                    one[0],
                    one[1],
                ]);
                let source = source(record, 48, record.point(56)?, 64)?;
                let parts = parts(record, 96)?;
                self.canvas
                    .picture(place, parts, Some(source), Mixing::Copy, 255);
            }
            80 | 81 => self.device_bits(kind, record)?,
            114 => {
                let opacity = record.byte(42)?;
                let mixing = match record.byte(43)? & 1 {
                    0 => Mixing::Copy,
                    _ => Mixing::Alpha,
                };
                self.stretch(record, 84, record.point(100)?, mixing, opacity)?;
            }
            116 => {
                let mixing = Mixing::Key(record.color(40)?);
                self.stretch(record, 84, record.point(100)?, mixing, 255)?;
            }
            118 => self.gradient(record)?,
            _ => return None,
        }
        Some(())
    }

    fn stretch(
        &mut self,
        record: Reader<'_>,
        at: usize,
        size: [f64; 2],
        mixing: Mixing,
        opacity: u8,
    ) -> Option<()> {
        let source = source(record, 44, size, 52)?;
        let place = frame(record.point(24)?, record.point(32)?);
        let parts = parts(record, at)?;
        self.canvas
            .picture(place, parts, Some(source), mixing, opacity);
        Some(())
    }

    /// Заливка прямоугольника без растра.
    fn pattern(&mut self, record: Reader<'_>, code: u32) -> Option<()> {
        let color = match code {
            0x00F0_0021 => self.canvas.state.brush,
            0x0000_0042 => Some([0; 3]),
            0x00FF_0062 => Some([255; 3]),
            0x00AA_0029 => None,
            _ => return None,
        };
        let ([x, y], [width, height]) = (record.point(24)?, record.point(32)?);
        if let Some(color) = color {
            let area = [[x, y], [x + width, y + height]];
            self.canvas.fill_area(area, color);
        }
        Some(())
    }

    fn device_bits(&mut self, kind: u32, record: Reader<'_>) -> Option<()> {
        let size = record.point(40)?;
        let (place, code) = match kind {
            81 => (record.point(72)?, record.u32(68)?),
            _ => (size, 0x00CC_0020),
        };
        let mixing = mixing(code)?;
        let source = Source {
            from: record.point(32)?,
            size,
            is_from_bottom: true,
        };
        let place = frame(record.point(24)?, place);
        let parts = parts(record, 48)?;
        self.canvas.picture(place, parts, Some(source), mixing, 255);
        Some(())
    }

    fn gradient(&mut self, record: Reader<'_>) -> Option<()> {
        let (count, meshes, mode) = (record.index(24)?, record.index(28)?, record.u32(32)?);
        let vertices = record.part(36, count.checked_mul(16)?)?;
        let vertex = |index: usize| {
            let own = Reader(vertices.get(index.checked_mul(16)?..)?);
            // Старший байт каждой из составляющих.
            let color = [own.byte(9)?, own.byte(11)?, own.byte(13)?];
            Some((own.point(0)?, color))
        };
        let length = if mode == 2 { 12 } else { 8 };
        let meshes = record.part(36 + vertices.len(), meshes.checked_mul(length)?)?;
        for mesh in meshes.chunks_exact(length) {
            if self.canvas.is_full() {
                break;
            }
            let mesh = Reader(mesh);
            let (one, two) = (vertex(mesh.index(0)?)?, vertex(mesh.index(4)?)?);
            if mode != 2 {
                let place = [two.0[0] - one.0[0], two.0[1] - one.0[1]];
                let pixels = shades(one.1, two.1, mode == 1);
                self.canvas.pixels(frame(one.0, place), pixels);
                continue;
            }
            // Треугольник заливается средним цветом вершин.
            self.canvas.miss();
            let three = vertex(mesh.index(8)?)?;
            let mut color = [0; 3];
            for (index, part) in color.iter_mut().enumerate() {
                let sum = [one.1, two.1, three.1].map(|color| u16::from(color[index]));
                *part = (sum.iter().sum::<u16>() / 3) as u8;
            }
            let steps = crate::canvas::polyline(&[one.0, two.0, three.0], true);
            self.canvas.fill_outline(steps, color);
        }
        Some(())
    }
}

/// Часть растра с учётом преобразования источника.
fn source(record: Reader<'_>, at: usize, size: [f64; 2], turn: usize) -> Option<Source> {
    let turn = matrix(record, turn)?;
    let turn = if turn.scale() > 0.0 {
        turn
    } else {
        Matrix::ONE
    };
    Some(Source {
        from: turn.apply(record.point(at)?),
        size: turn.turn(size),
        is_from_bottom: false,
    })
}

fn shades(from: [u8; 3], to: [u8; 3], is_vertical: bool) -> Pixels {
    let mut rgba = Vec::with_capacity(SHADES as usize * 4);
    for step in 0..SHADES {
        for (from, to) in from.into_iter().zip(to) {
            let (from, to) = (u32::from(from), u32::from(to));
            let last = SHADES - 1;
            rgba.push(((from * (last - step) + to * step) / last) as u8);
        }
        rgba.push(255);
    }
    let (width, height) = if is_vertical {
        (1, SHADES)
    } else {
        (SHADES, 1)
    };
    Pixels {
        width,
        height,
        rgba,
    }
}
