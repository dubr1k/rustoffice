//! Оформление символов, линии и заливка.

use ro_codecs::bytes::Put;
use ro_manuscript::{
    Edge, Revision, RevisionKind, Script, Stroke, TextLook, Underline, date, language,
};

use super::names::Names;
use super::prls::{Prls, length};
use super::styles::Slots;
use crate::colors::nearest;

/// Обычный цвет.
const AUTO: u32 = 0xFF00_0000;

/// Точный цвет.
pub fn color(own: Option<[u8; 3]>) -> u32 {
    own.map_or(AUTO, |[red, green, blue]| {
        u32::from_le_bytes([red, green, blue, 0])
    })
}

/// Сплошная заливка с точным цветом.
pub fn shade(fill: Option<[u8; 3]>) -> Vec<u8> {
    let mut output = Vec::new();
    output.put_u32(AUTO);
    output.put_u32(color(fill));
    output.put_u16(0);
    output
}

/// Заливка цветом палитры в одном слове.
pub fn old_shade(fill: [u8; 3]) -> u16 {
    u16::from(nearest(fill).0) << 5
}

/// Вид линии и толщина. Толстая линия в Word — это широкая одинарная.
fn stroke(edge: &Edge) -> (u8, u8) {
    let (kind, width) = match edge.stroke {
        Stroke::Single => (1, edge.width),
        Stroke::Thick => (1, edge.width.saturating_mul(2)),
        Stroke::Double => (3, edge.width),
        Stroke::Dotted => (6, edge.width),
        Stroke::Dashed => (7, edge.width),
    };
    (kind, width.clamp(2, 255) as u8)
}

/// Линия с точным цветом. Нулевая толщина отменяет линию.
pub fn edge(own: &Edge) -> Vec<u8> {
    let mut output = Vec::new();
    if own.width == 0 {
        output.put_u32(AUTO);
        output.put_u32(0);
        return output;
    }
    let (kind, width) = stroke(own);
    output.put_u32(color(own.color));
    output.put(&[width, kind, own.space.min(31) as u8, 0]);
    output
}

/// Линия с цветом палитры: её читает и Word 97.
pub fn old_edge(own: &Edge) -> [u8; 4] {
    if own.width == 0 {
        return [0xFF; 4];
    }
    let (kind, width) = stroke(own);
    let index = own.color.map_or(0, |color| nearest(color).0);
    [width, kind, index, own.space.min(31) as u8]
}

/// Правки символов поверх стиля.
pub fn text(look: &TextLook, names: &mut Names, slots: &Slots) -> Prls {
    let mut output = Prls::default();
    // Стиль стирает всё, что стоит до него.
    let style = look.style.as_deref().and_then(|id| slots.character(id));
    if let Some(style) = style {
        output.word(0x4A30, style);
    }
    if let Some(revision) = &look.revision {
        reviewed(revision, names, &mut output);
    }
    for (id, value) in [
        (0x0835, look.bold),
        (0x0836, look.italic),
        (0x0837, look.strike),
        (0x2A53, look.double_strike),
        (0x083A, look.small_caps),
        (0x083B, look.caps),
        (0x083C, look.hidden),
    ] {
        output.flag(id, value);
    }
    if let Some(underline) = look.underline {
        output.byte(
            0x2A3E,
            match underline {
                Underline::None => 0,
                Underline::Single => 1,
                Underline::Words => 2,
                Underline::Double => 3,
                Underline::Dotted => 4,
                Underline::Thick => 6,
                Underline::Dashed => 7,
                Underline::Wave => 0x0B,
            },
        );
    }
    if let Some(size) = look.half_points {
        output.word(0x4A43, size.clamp(2, 3276));
    }
    if let Some(name) = &look.font {
        // Шрифт латиницы, иероглифов и всех остальных букв.
        let font = names.font(name);
        for id in [0x4A4F, 0x4A50, 0x4A51] {
            output.word(id, font);
        }
    }
    if let Some(script) = look.script {
        output.byte(
            0x2A48,
            match script {
                Script::Normal => 0,
                Script::Above => 1,
                Script::Below => 2,
            },
        );
    }
    if let Some(own) = look.color {
        output.byte(0x2A42, nearest(own).0);
        output.long(0x6870, color(Some(own)));
    }
    if let Some(own) = look.background {
        match nearest(own) {
            (index, true) => output.byte(0x2A0C, index),
            _ => output.data(0xCA71, &shade(Some(own))),
        }
    }
    if let Some(spacing) = look.spacing {
        output.length(0x8840, spacing);
    }
    if let Some(raise) = look.raise {
        output.word(0x4845, length(raise).cast_unsigned());
    }
    if let Some(number) = look.language.as_deref().and_then(language::number) {
        output.word(0x486D, number);
        output.word(0x4873, number);
    }
    output
}

fn reviewed(revision: &Revision, names: &mut Names, output: &mut Prls) {
    let author = names.author(&revision.author);
    let (mark, who, when) = match revision.kind {
        RevisionKind::Inserted => (0x0801, 0x4804, 0x6805),
        RevisionKind::Deleted => (0x0800, 0x4863, 0x6864),
    };
    output.byte(mark, 1);
    output.word(who, author);
    output.long(when, date::to_packed(&revision.date));
}
