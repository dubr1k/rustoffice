//! Статистика строк использует тот же перенос, что каретка и печать.
use super::Layout;
use crate::WriterView;
use ro_writer::{Position, Selection};

impl WriterView {
    /// Физические страницы и строки основного текста с таблицами.
    /// При отсутствии выделения вызывающий передаёт None.
    pub fn count_layout(&self, selection: Option<Selection>) -> (usize, usize) {
        self.layout.count(selection, false)
    }

    /// Сноска относится к выделению, когда в него входит её знак.
    pub fn count_layout_with_notes(
        &self,
        selection: Option<Selection>,
        notes: bool,
    ) -> (usize, usize) {
        self.layout.count(selection, notes)
    }
}

impl Layout {
    /// Байты позиции относятся к тексту модели. В вёрстке объект,
    /// например знак сноски, мог быть заменён знаком другой длины.
    fn address(&self, at: Position) -> Option<(usize, usize)> {
        let (index, cached) = self.cache.get(&at.paragraph)?;
        Some((*index, ro_text::char_at(cached.paragraph.text(), at.offset)))
    }

    pub(super) fn count(&self, selection: Option<Selection>, notes: bool) -> (usize, usize) {
        let range = if let Some(selected) = selection {
            let (Some(a), Some(b)) = (self.address(selected.anchor), self.address(selected.head))
            else {
                return (0, 0);
            };
            a.min(b)..a.max(b)
        } else {
            (0, 0)..(self.placed.len(), 0)
        };
        let mut lines = 0;
        let mut nonempty = 0;
        let mut first = usize::MAX;
        let mut last = 0;
        let (begin, start) = range.start;
        let (end, finish) = range.end;
        for (index, text) in self.placed.iter().enumerate().take(end + 1).skip(begin) {
            if text.paragraph.is_none() {
                continue;
            }
            let from = if index == begin { start } else { 0 };
            let to = if index == end { finish } else { usize::MAX };
            if from >= to {
                continue;
            }
            let mut symbol = 0;
            for piece in text.pieces.iter().filter(|piece| !piece.is_copy) {
                for row_index in piece.rows.clone() {
                    if symbol >= to {
                        break;
                    }
                    let row = &text.galley.rows[row_index];
                    let left = from.saturating_sub(symbol);
                    let right = (to - symbol).min(row.glyphs.len());
                    symbol += crate::cuts::count(row);
                    // На месте переноса выделение начинается в следующей строке.
                    // У последней строки есть ещё и знак абзаца.
                    if symbol <= from && row_index + 1 < text.galley.rows.len() {
                        continue;
                    }
                    first = first.min(piece.page);
                    last = last.max(piece.page + 1);
                    lines += 1;
                    // Пустые строки между строками текста считаются, в конце нет.
                    if left < right
                        && row.glyphs[left..right]
                            .iter()
                            .any(|g| !g.chr.is_whitespace() || g.chr == '\u{a0}')
                    {
                        nonempty = lines;
                    }
                }
            }
        }
        let pages = if selection.is_none() {
            self.pages.len()
        } else {
            last.saturating_sub(first)
        };
        if notes {
            for note in self.note_lines.values() {
                if note.marks.iter().any(|mark| range.contains(mark)) {
                    nonempty += note.lines;
                }
            }
        }
        (pages, nonempty)
    }
}
