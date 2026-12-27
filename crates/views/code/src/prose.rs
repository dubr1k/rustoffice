//! Правописание в комментариях и текстовых сообщениях. Лексемы приходят
//! из раскраски. Координаты нужны в знаках, а словарь работает с байтами.

use std::ops::Range;

use egui::{Galley, Painter, Pos2};
use ro_view_kit::Proof;

pub(crate) struct Part {
    row: usize,
    first: usize,
    bytes: Range<usize>,
}

/// Отрезки идут по порядку, без пересечений. Комментарий может занимать
/// несколько строк, из которых на экране видна только последняя.
pub(crate) fn parts(text: &str, ranges: impl Iterator<Item = Range<usize>>) -> Vec<Part> {
    let (mut at, mut row, mut first) = (0, 0, 0);
    let mut parts = Vec::new();
    for range in ranges {
        let Some((before, body)) = text.get(at..range.start).zip(text.get(range.clone())) else {
            continue;
        };
        first += before.chars().count();
        row += before.bytes().filter(|byte| *byte == b'\n').count();
        at = range.start;
        for line in body.split_inclusive('\n') {
            let content = line.trim_end();
            if !content.is_empty() {
                parts.push(Part {
                    row,
                    first,
                    bytes: at..at + content.len(),
                });
            }
            at += line.len();
            first += line.chars().count();
            row += usize::from(line.ends_with('\n'));
        }
    }
    parts
}

pub(crate) fn mark(parts: &[Part], proof: &Proof, painter: &Painter, galley: &Galley, at: Pos2) {
    let clip = painter.clip_rect();
    let top = galley
        .rows
        .partition_point(|row| at.y + row.rect().bottom() < clip.top());
    let start = parts.partition_point(|part| part.row < top);
    for part in &parts[start..] {
        let Some(row) = galley.rows.get(part.row) else {
            break;
        };
        if at.y + row.rect().top() > clip.bottom() {
            break;
        }
        if row.size.y == 0. {
            continue;
        }
        let Some(text) = galley.text().get(part.bytes.clone()) else {
            continue;
        };
        proof.mark_all(painter, galley, at, text, |byte| {
            part.first + text[..byte].chars().count()
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prose_keeps_global_character_positions_across_lines() {
        let text = "ёж = 🍏 'превет _\r\n мир\nx = \"teh letter\" 'да";
        let ranges = ["превет _\r\n мир", "teh letter", "да"]
            .into_iter()
            .map(|own| {
                let start = text.find(own).unwrap();
                start..start + own.len()
            });
        let parts = parts(text, ranges);
        let found: Vec<_> = parts
            .iter()
            .map(|part| {
                assert_eq!(text[..part.bytes.start].chars().count(), part.first);
                (part.row, &text[part.bytes.clone()])
            })
            .collect();
        assert_eq!(
            found,
            [(0, "превет _"), (1, " мир"), (2, "teh letter"), (2, "да")]
        );
    }
}
