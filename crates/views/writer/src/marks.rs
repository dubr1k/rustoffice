//! Непечатаемые знаки поверх уже свёрстанных строк.
use std::ops::Range;

use egui::{Align2, Color32, FontId, Galley, Painter, Pos2, vec2};

fn ending(manual: bool, last: bool) -> Option<&'static str> {
    match (manual, last) {
        (true, _) => Some("↵"),
        (false, true) => Some("¶"),
        _ => None,
    }
}

pub(crate) fn paint(painter: &Painter, galley: &Galley, rows: Range<usize>, origin: Pos2) {
    let ink = Color32::from_rgb(50, 105, 163);
    for index in rows {
        let row = &galley.rows[index];
        let rect = row.rect().translate(origin.to_vec2());
        if !painter.clip_rect().y_range().intersects(rect.y_range()) {
            continue;
        }
        let size = (rect.height() * 0.78).clamp(6.0, 40.0);
        let y = rect.center().y;
        for glyph in &row.glyphs {
            let x = rect.left() + glyph.pos.x + glyph.advance_width * 0.5;
            let center = egui::pos2(x, y);
            match glyph.chr {
                ' ' => {
                    painter.circle_filled(center, size * 0.08, ink);
                }
                '\u{a0}' => {
                    painter.circle_stroke(center, size * 0.12, (1.0, ink));
                }
                '\t' => {
                    let width = glyph.advance_width.min(size * 1.5) * 0.8;
                    painter.arrow(
                        center - vec2(width * 0.5, 0.0),
                        vec2(width, 0.0),
                        (1.0, ink),
                    );
                }
                _ => {}
            }
        }
        if let Some(sign) = ending(row.ends_with_newline, index + 1 == galley.rows.len()) {
            let end = row.glyphs.last().map_or(0.0, |glyph| glyph.max_x());
            painter.text(
                egui::pos2(rect.left() + end + 1.0, y),
                Align2::LEFT_CENTER,
                sign,
                FontId::proportional(size),
                ink,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_explicit_breaks_and_paragraph_ends_have_signs() {
        assert_eq!(ending(false, false), None);
        assert_eq!(ending(true, false), Some("↵"));
        assert_eq!(ending(false, true), Some("¶"));
    }
}
