//! Оформление букв и абзацев в мерах Word.

use ro_manuscript::{
    Align, Leading, Line, ParagraphLook, Script, Tab, TabAlign, TextLook, Underline,
};

use crate::text::{self, Caps, Letters, Paragraph};

/// Дальше отступы Word не принимает.
const MAX: f64 = 1_584.0;

/// Двадцатые доли пункта.
pub fn twips(points: f64) -> i32 {
    (points.clamp(-MAX, MAX) * 20.0).round() as i32
}

/// `size` — действующий кегль: от него считается разрядка.
pub fn letters(own: &Letters, size: f64) -> TextLook {
    let caps = |kind: Caps| own.caps.map(|own| own == kind);
    TextLook {
        font: own.font.clone(),
        half_points: own
            .size
            .map(|own| (own * 2.0).round().clamp(2.0, 3276.0) as u16),
        bold: own.bold,
        italic: own.italic,
        underline: own.underline.map(|own| match own {
            text::Underline::None => Underline::None,
            text::Underline::Single => Underline::Single,
            text::Underline::Double => Underline::Double,
            text::Underline::Wave => Underline::Wave,
        }),
        strike: own.strike,
        caps: caps(Caps::All),
        small_caps: caps(Caps::Small),
        script: own.script.map(|own| match own {
            text::Script::Normal => Script::Normal,
            text::Script::Above => Script::Above,
            text::Script::Below => Script::Below,
        }),
        color: own.color.map(|own| own.flat()),
        background: own.background.flatten().map(|own| own.flat()),
        spacing: own.tracking.map(|own| twips(own * size)),
        raise: own.raise.map(|own| (own * 2.0).round() as i32),
        language: own.language.clone(),
        ..TextLook::default()
    }
}

fn tab(own: &text::Tab) -> Tab {
    Tab {
        place: twips(own.place),
        align: match own.align {
            text::TabAlign::Left => TabAlign::Start,
            text::TabAlign::Center => TabAlign::Center,
            text::TabAlign::Right => TabAlign::End,
            text::TabAlign::Decimal => TabAlign::Decimal,
        },
        leader: match own.leader {
            None => Line::None,
            Some('.' | '…' | '·') => Line::Dots,
            Some('-' | '–') => Line::Dashes,
            Some(_) => Line::Solid,
        },
    }
}

/// `full` — те же свойства вместе с унаследованными: отступ первой строки в
/// Word отсчитан от остальных.
pub fn paragraph(own: &Paragraph, full: &Paragraph) -> ParagraphLook {
    let has_first = own.first.is_some() || own.left.is_some();
    let first = has_first.then(|| {
        let left = full.left.unwrap_or(0.0);
        twips(full.first.unwrap_or(left) - left)
    });
    ParagraphLook {
        align: own.align.map(|own| match own {
            text::Align::Left | text::Align::Natural => Align::Start,
            text::Align::Center => Align::Center,
            text::Align::Right => Align::End,
            text::Align::Justify => Align::Justify,
        }),
        before: own.before.map(|own| twips(own.max(0.0))),
        after: own.after.map(|own| twips(own.max(0.0))),
        start: own.left.map(twips),
        end: own.right.map(twips),
        first,
        leading: own.leading.map(|own| match own {
            text::Leading::Times(own) => {
                Leading::Lines((own.clamp(0.1, 100.0) * 240.0).round() as i32)
            }
            text::Leading::AtLeast(own) => Leading::AtLeast(twips(own.max(0.0))),
            text::Leading::Exactly(own) => Leading::Exactly(twips(own.max(1.0))),
        }),
        tabs: own.tabs.iter().flatten().map(tab).collect(),
        page_break: own.page_break,
        keep_next: own.keep_next,
        keep_lines: own.keep_lines,
        widow_control: own.widows,
        fill: own.fill.flatten().map(|own| own.flat()),
        outline: own
            .outline
            .filter(|own| (1..=9).contains(own))
            .map(|own| own as u8 - 1),
        ..ParagraphLook::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_line_is_measured_from_the_others() {
        let own = Paragraph {
            left: Some(36.0),
            first: Some(18.0),
            ..Paragraph::default()
        };
        let look = paragraph(&own, &own);
        assert_eq!((look.start, look.first), (Some(720), Some(-360)));
    }
}
