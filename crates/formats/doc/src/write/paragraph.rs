//! Оформление абзаца.

use ro_codecs::bytes::Put;
use ro_manuscript::{Align, Leading, Line, NO_LIST, ParagraphLook, TabAlign};

use super::look;
use super::prls::{Prls, length, size};

/// Больше табуляций у абзаца Word не хранит.
const MAX_TABS: usize = 64;
/// Больше списков документ не различает.
pub const MAX_LISTS: usize = 0x07FE;

pub fn look(look: &ParagraphLook, output: &mut Prls) {
    if let Some(align) = look.align {
        output.byte(
            0x2403,
            match align {
                Align::Start => 0,
                Align::Center => 1,
                Align::End => 2,
                Align::Justify => 3,
            },
        );
    }
    output.flag(0x2405, look.keep_lines);
    output.flag(0x2406, look.keep_next);
    output.flag(0x2407, look.page_break);
    match look.list {
        Some((NO_LIST, _)) => output.word(0x460B, 0),
        Some((list, level)) if list < MAX_LISTS => {
            output.byte(0x260A, level.min(8));
            output.word(0x460B, list as u16 + 1);
        }
        _ => {}
    }
    tabs(look, output);
    for (id, value) in [
        (0x840E, look.end),
        (0x840F, look.start),
        (0x8411, look.first),
    ] {
        if let Some(value) = value {
            output.length(id, value);
        }
    }
    if let Some(leading) = look.leading {
        let (size, is_multiple) = match leading {
            Leading::Lines(size) => (length(size.max(1)), 1),
            Leading::AtLeast(size) => (length(size.max(1)), 0),
            Leading::Exactly(size) => (length(-size.max(1)), 0),
        };
        output.long(
            0x6412,
            u32::from(size.cast_unsigned()) | u32::from(is_multiple as u16) << 16,
        );
    }
    for (id, value) in [(0xA413, look.before), (0xA414, look.after)] {
        if let Some(value) = value {
            output.word(id, size(value));
        }
    }
    // Стороны в общем описании: сверху, справа, снизу, слева.
    let sides = [
        (0x6424, 0xC64E),
        (0x6427, 0xC651),
        (0x6426, 0xC650),
        (0x6425, 0xC64F),
    ];
    for ((old, new), edge) in sides.into_iter().zip(look.edges) {
        if let Some(edge) = edge {
            if edge.width > 0 {
                output.long(old, u32::from_le_bytes(look::old_edge(&edge)));
            }
            output.data(new, &look::edge(&edge));
        }
    }
    if let Some(fill) = look.fill {
        output.word(0x442D, look::old_shade(fill));
        output.data(0xC64D, &look::shade(Some(fill)));
    }
    output.flag(0x2431, look.widow_control);
    if let Some(outline) = look.outline {
        output.byte(0x2640, outline.min(9));
    }
    output.flag(0x246D, look.contextual);
}

fn tabs(look: &ParagraphLook, output: &mut Prls) {
    let mut tabs: Vec<_> = look.tabs.iter().take(MAX_TABS).collect();
    if tabs.is_empty() {
        return;
    }
    tabs.sort_by_key(|tab| tab.place);
    // Отменённых табуляций нет.
    let mut data = vec![0, tabs.len() as u8];
    for tab in &tabs {
        data.put(&length(tab.place).to_le_bytes());
    }
    for tab in &tabs {
        let align = match tab.align {
            TabAlign::Start => 0,
            TabAlign::Center => 1,
            TabAlign::End => 2,
            TabAlign::Decimal => 3,
        };
        let leader = match tab.leader {
            Line::None => 0,
            Line::Dots => 1,
            Line::Dashes => 2,
            Line::Solid => 3,
        };
        data.put_u8(align | leader << 3);
    }
    output.data(0xC60D, &data);
}
