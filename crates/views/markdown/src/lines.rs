//! Строки исходника. После правки пересчитываются только изменённые.

mod blocks;
mod cache;

use crate::row::Row;
use ro_view_kit::Colors;
use std::ops::Range;
use std::sync::Arc;

use crate::grammar::{Grammar, Ink};
use crate::stack::Stack;

/// Ограничение для внешней грамматики LaTeX с разбором целого файла.
const MAX_INKS: usize = 4 << 20;

#[derive(Default)]
pub(crate) struct Lines {
    /// Начало каждой строки в байтах.
    starts: Vec<usize>,
    /// Прежний текст: по нему видно, какие строки изменились.
    text: String,
    cache: std::cell::RefCell<cache::Cache>,
    /// Каретка, попадание мыши и рисование используют одну вёрстку.
    long_row: std::cell::RefCell<Option<(usize, Colors, Arc<Row>)>>,
    pub language: Option<ro_markdown::CodeLanguage>,
    previous_language: Option<ro_markdown::CodeLanguage>,
    /// Язык исходника. `None` — Markdown.
    pub grammar: Option<&'static Grammar>,
    /// Раскраска всего текста на другом языке.
    pub inks: Vec<(Range<usize>, Ink)>,
    pub stack: Stack,
    pub folds: ro_view_kit::code::Folds,
    pub detected: ro_view_kit::code::Indent,
    pair: Option<(usize, Option<[usize; 2]>)>,
}

impl Lines {
    pub fn layout(&self, index: usize, colors: Colors, build: impl FnOnce() -> Row) -> Arc<Row> {
        if self.range(index).len() < 1024 {
            return Arc::new(build());
        }
        if let Some((line, theme, row)) = self.long_row.borrow().as_ref()
            && *line == index
            && *theme == colors
        {
            return Arc::clone(row);
        }
        let row = Arc::new(build());
        self.long_row
            .replace(Some((index, colors, Arc::clone(&row))));
        row
    }

    /// Число строк уже известно из счётчиков модели. Небольшой запас
    /// оставляет место для Enter без перераспределения больших массивов.
    pub fn reserve(&mut self, count: usize) {
        if self.starts.is_empty() && count >= 1024 {
            let capacity = count + count / 64;
            self.starts.reserve_exact(capacity);
            self.stack.reserve(capacity);
        }
    }

    /// `columns` — сколько знаков помещается в ширину, `row` — высота строки.
    pub fn update(&mut self, text: &str, columns: usize, row: f32, is_restyled: bool) {
        let first = self.starts.is_empty();
        let changed_language = self.previous_language != self.language;
        if changed_language {
            self.previous_language = self.language;
            self.cache = Default::default();
            self.folds.clear();
            self.stack.hide(&[]);
            use ro_markdown::CodeLanguage as Lang;
            use ro_view_kit::code::Indent;
            let fallback = match self.language {
                Some(Lang::Go | Lang::Plain) => Indent::Tab,
                Some(Lang::Yaml) => Indent::Two,
                _ => Indent::Four,
            };
            self.detected = Indent::detect(text, fallback);
        }
        let estimate =
            |line: &str| line.chars().count().div_ceil(columns.max(1)).max(1) as f32 * row;
        if first || is_restyled {
            self.long_row.get_mut().take();
            self.stack
                .splice(0..self.stack.len(), text.split('\n').map(estimate));
        }
        if first {
            self.starts.push(0);
            self.starts
                .extend(text.match_indices('\n').map(|(i, _)| i + 1));
            text.clone_into(&mut self.text);
        } else if self.text != text {
            let (prefix, suffix) = difference(&self.text, text);
            let first_line = self.line_of(prefix);
            let last = self.line_of(self.text.len() - suffix);
            let from = self.starts[first_line];
            let end = self.starts.get(last + 1).map_or(self.text.len(), |i| i - 1);
            let new_end = text.len() - (self.text.len() - end);
            let changed = &text[from..new_end];
            let added = changed.matches('\n').count() + 1;
            self.folds.splice(first_line, last + 1 - first_line, added);
            self.stack.hide(self.folds.hidden());
            if !is_restyled {
                self.stack
                    .splice(first_line..last + 1, changed.split('\n').map(estimate));
            }
            self.cache
                .get_mut()
                .splice(first_line, last + 1 - first_line, added);
            self.starts.splice(
                first_line + 1..last + 1,
                changed.match_indices('\n').map(|(at, _)| from + at + 1),
            );
            if end != new_end {
                for start in &mut self.starts[first_line + added..] {
                    *start = *start - end + new_end;
                }
            }
            if text.len() > self.text.capacity() && self.text.len() >= 1 << 20 {
                // У копии индекса тот же небольшой запас, что у исходника.
                self.text
                    .reserve_exact(text.len() - self.text.len() + text.len() / 16);
            }
            self.text.replace_range(from..end, changed);
        } else if !changed_language {
            return;
        }
        self.pair = None;
        self.long_row.get_mut().take();
        if self.language.is_none()
            && let Some(grammar) = self.grammar
        {
            if text.len() <= MAX_INKS {
                self.inks = (grammar.inks)(text);
            } else {
                self.inks.clear();
            }
        }
    }

    pub fn len(&self) -> usize {
        self.starts.len()
    }

    /// Номер строки с нуля.
    pub fn line_of(&self, offset: usize) -> usize {
        self.starts
            .partition_point(|start| *start <= offset)
            .saturating_sub(1)
    }

    /// Строка без знаков конца.
    pub fn range(&self, line: usize) -> Range<usize> {
        let start = self.starts.get(line).copied().unwrap_or(self.text.len());
        let end = match self.starts.get(line + 1) {
            Some(next) => next - 1,
            None => self.text.len(),
        };
        let content = self.text[start..end].trim_end_matches('\r');
        start..start + content.len()
    }
}

/// Равные префикс и суффикс ищем блоками. Границы байтов могут попасть
/// внутрь UTF-8, для срезов выше берём только целые строки.
fn difference(old: &str, new: &str) -> (usize, usize) {
    let (a, b) = (old.as_bytes(), new.as_bytes());
    let mut head = 0;
    let limit = a.len().min(b.len());
    while head + 128 <= limit && a[head..head + 128] == b[head..head + 128] {
        head += 128;
    }
    while head < limit && a[head] == b[head] {
        head += 1;
    }
    let mut tail = 0;
    while head + tail + 128 <= limit
        && a[a.len() - tail - 128..a.len() - tail] == b[b.len() - tail - 128..b.len() - tail]
    {
        tail += 128;
    }
    while head + tail < limit && a[a.len() - tail - 1] == b[b.len() - tail - 1] {
        tail += 1;
    }
    (head, tail)
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod height_tests {
    use super::*;

    #[test]
    fn edits_touch_only_changed_lines() {
        let mut lines = Lines::default();
        lines.update("один\r\nдва\r\nтри", 10, 20.0, false);
        assert_eq!((lines.len(), lines.stack.len()), (3, 3));
        assert_eq!(lines.range(0), 0..8);
        assert!(lines.stack.measure(0, 33.0));
        assert!(lines.stack.measure(2, 44.0));
        for text in [
            "один\r\nдва с половиной\r\nтри",
            "один\r\nдва\r\nдва\r\nтри",
        ] {
            lines.update(text, 10, 20.0, false);
            let last = lines.len() - 1;
            assert_eq!(lines.stack.total() - lines.stack.top(last), 44.0, "{text}");
        }
        for text in ["один\r\nтри", "один\r\nи\r\nтри"] {
            lines.update(text, 10, 20.0, false);
            assert_eq!(lines.stack.len(), text.split('\n').count(), "{text}");
            assert_eq!(lines.stack.top(1), 33.0, "{text}");
        }
        lines.update("", 10, 20.0, false);
        assert_eq!((lines.len(), lines.range(0)), (1, 0..0));
        // Общие байты соседних букв не разрывают символ.
        lines.update("р", 10, 20.0, false);
        lines.update("с", 10, 20.0, false);
        assert_eq!(lines.range(0), 0..2);
    }
}
