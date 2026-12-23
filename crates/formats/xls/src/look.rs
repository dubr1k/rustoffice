//! Шрифты и оформление ячеек.

use ro_codecs::bytes::Bytes;
use ro_ledger::{Align, Edge, Edges, Font, Look, Script, Underline, VerticalAlign};
use ro_sheets::BorderLine;

use crate::palette::Palette;
use crate::text;

pub const LINES: [BorderLine; 13] = [
    BorderLine::Thin,
    BorderLine::Medium,
    BorderLine::Dashed,
    BorderLine::Dotted,
    BorderLine::Thick,
    BorderLine::Double,
    BorderLine::Hair,
    BorderLine::MediumDashed,
    BorderLine::DashDot,
    BorderLine::MediumDashDot,
    BorderLine::DashDotDot,
    BorderLine::MediumDashDotDot,
    BorderLine::SlantDashDot,
];

/// Вид линии по номеру. Ноль — линии нет.
pub fn line(index: u32) -> Option<BorderLine> {
    LINES.get((index as usize).checked_sub(1)?).copied()
}

/// Цвет заливки: сплошной или смесь цветов узора.
pub fn mixed(pattern: u32, front: Option<[u8; 3]>, back: Option<[u8; 3]>) -> Option<[u8; 3]> {
    let share = match pattern {
        0 => return None,
        1 => return Some(front.unwrap_or_default()),
        3 => 0.75,
        4 | 11..=16 => 0.25,
        17 => 0.125,
        18 => 0.0625,
        _ => 0.5,
    };
    let front = front.unwrap_or_default();
    let back = back.unwrap_or([0xFF; 3]);
    let mix = |at: usize| {
        let mixed = f64::from(front[at]) * share + f64::from(back[at]) * (1.0 - share);
        mixed.round() as u8
    };
    Some([mix(0), mix(1), mix(2)])
}

pub fn underline(index: u16) -> Underline {
    match index & 0xFF {
        0 => Underline::None,
        2 | 0x22 => Underline::Double,
        _ => Underline::Single,
    }
}

pub fn script(index: u16) -> Script {
    match index {
        1 => Script::Above,
        2 => Script::Below,
        _ => Script::Normal,
    }
}

pub fn font(mut input: Bytes, palette: &Palette) -> Option<Font> {
    let size = f64::from(input.u16()?) / 20.0;
    let flags = input.u16()?;
    let color = palette.color(input.u16()?);
    let bold = input.u16()? >= 600;
    let script = self::script(input.u16()?);
    let underline = self::underline(u16::from(input.u8()?));
    input.skip(3)?;
    let name = text::short(&mut input)?;
    Some(Font {
        name,
        size: size.clamp(1.0, 409.0),
        bold,
        italic: flags & 2 != 0,
        underline,
        strike: flags & 8 != 0,
        script,
        color,
    })
}

/// Оформление ячейки до подстановки шрифта и числового формата.
#[derive(Debug, Clone, Default)]
pub struct Raw {
    pub font: u16,
    pub format: u16,
    pub look: Look,
    pattern: u32,
    front: Option<[u8; 3]>,
    back: Option<[u8; 3]>,
    /// Точный цвет текста.
    ink: Option<[u8; 3]>,
}

pub fn raw(mut input: Bytes, palette: &Palette) -> Option<Raw> {
    let (font, format) = (input.u16()?, input.u16()?);
    let kind = input.u16()?;
    let [align, rotation, indent, _] = input.array()?;
    let (borders, more, fill) = (input.u32()?, input.u32()?, input.u16()?);
    let color = |value: u32| palette.color((value & 0x7F) as u16);
    let edge = |index: u32, own: u32| {
        Some(Edge {
            line: line(index & 15)?,
            color: color(own),
        })
    };
    let look = Look {
        edges: Edges {
            sides: [
                edge(borders, borders >> 16),
                edge(borders >> 4, borders >> 23),
                edge(borders >> 8, more),
                edge(borders >> 12, more >> 7),
            ],
            diagonal: edge(more >> 21, more >> 14),
            falls: borders >> 30 & 1 != 0,
            rises: borders >> 31 != 0,
        },
        horizontal: match align & 7 {
            1 => Align::Left,
            2 => Align::Center,
            3 => Align::Right,
            4 => Align::Fill,
            5 => Align::Justify,
            6 => Align::Across,
            7 => Align::Distributed,
            _ => Align::General,
        },
        vertical: match align >> 4 & 7 {
            0 => VerticalAlign::Top,
            1 => VerticalAlign::Center,
            3 => VerticalAlign::Justify,
            4 => VerticalAlign::Distributed,
            _ => VerticalAlign::Bottom,
        },
        wrap: align & 8 != 0,
        shrinks: indent & 16 != 0,
        rotation: match i16::from(rotation) {
            255 => Look::STACKED,
            turn if turn > 90 => (90 - turn).max(-90),
            turn => turn,
        },
        indent: indent & 15,
        is_locked: kind & 1 != 0,
        hides_formula: kind & 2 != 0,
        ..Look::default()
    };
    Some(Raw {
        font,
        format,
        look,
        pattern: more >> 26 & 63,
        front: color(u32::from(fill)),
        back: color(u32::from(fill) >> 7),
        ink: None,
    })
}

impl Raw {
    /// Точные цвета, которых нет в палитре.
    pub fn extend(&mut self, mut input: Bytes, palette: &Palette) -> Option<()> {
        let count = input.u16()?;
        for _ in 0..count {
            let kind = input.u16()?;
            let size = usize::from(input.u16()?).checked_sub(4)?;
            let mut data = Bytes::new(input.take(size)?);
            if kind == 0x0F {
                self.look.indent = data.u16()?.min(250) as u8;
                continue;
            }
            let Some(color) = palette.full(&mut data) else {
                continue;
            };
            let edges = &mut self.look.edges;
            let side = match kind {
                0x04 => {
                    self.front = Some(color);
                    continue;
                }
                0x05 => {
                    self.back = Some(color);
                    continue;
                }
                0x0D => {
                    self.ink = Some(color);
                    continue;
                }
                0x07 => &mut edges.sides[2],
                0x08 => &mut edges.sides[3],
                0x09 => &mut edges.sides[0],
                0x0A => &mut edges.sides[1],
                0x0B => &mut edges.diagonal,
                _ => continue,
            };
            if let Some(side) = side {
                side.color = Some(color);
            }
        }
        Some(())
    }

    pub fn finish(self, font: Option<&Font>, code: Option<&String>) -> Look {
        let mut look = self.look;
        if let Some(font) = font {
            look.font = font.clone();
        }
        if self.ink.is_some() {
            look.font.color = self.ink;
        }
        if let Some(code) = code {
            look.number.clone_from(code);
        }
        look.fill = mixed(self.pattern, self.front, self.back);
        look
    }
}
