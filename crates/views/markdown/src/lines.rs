//! Строки исходника. После правки пересчитываются только изменённые.

use std::ops::Range;

use crate::grammar::{Grammar, Ink};
use crate::highlight::{Fence, fences};
use crate::stack::Stack;

/// Текст длиннее этого не раскрашивается: набор в нём отставал бы.
const MAX_INKS: usize = 4 << 20;

#[derive(Default)]
pub(crate) struct Lines {
    /// Начало каждой строки в байтах.
    starts: Vec<usize>,
    /// Прежний текст: по нему видно, какие строки изменились.
    text: String,
    /// Строка внутри блока кода или на его границе.
    pub fences: Vec<Fence>,
    /// Язык исходника. `None` — Markdown.
    pub grammar: Option<&'static Grammar>,
    /// Раскраска всего текста на другом языке.
    pub inks: Vec<(Range<usize>, Ink)>,
    pub stack: Stack,
}

impl Lines {
    /// `columns` — сколько знаков помещается в ширину, `row` — высота строки.
    pub fn update(&mut self, text: &str, columns: usize, row: f32, is_restyled: bool) {
        let is_first = self.starts.is_empty();
        if !is_first && !is_restyled && self.text == text {
            return;
        }
        let estimate = |line: &str| {
            let rows = line.chars().count().div_ceil(columns.max(1)).max(1);
            rows as f32 * row
        };
        let count = |text: &str| text.bytes().filter(|byte| *byte == b'\n').count();
        if is_first || is_restyled {
            let all = 0..self.stack.len();
            self.stack.splice(all, text.split('\n').map(estimate));
        } else {
            let same = |(a, b): &(u8, u8)| a == b;
            let pairs = self.text.bytes().zip(text.bytes());
            let start = pairs.take_while(same).count();
            let rest = self.text.len().min(text.len()) - start;
            let pairs = self.text.bytes().rev().zip(text.bytes().rev());
            let end = pairs.take(rest).take_while(same).count();
            let line_start = |text: &str| {
                let head = &text.as_bytes()[..start];
                head.iter()
                    .rposition(|byte| *byte == b'\n')
                    .map_or(0, |at| at + 1)
            };
            let line_end = |text: &str| {
                let tail = &text.as_bytes()[text.len() - end..];
                let found = tail.iter().position(|byte| *byte == b'\n');
                found.map_or(text.len(), |at| text.len() - end + at)
            };
            // Границы стоят у переводов строк, символы не разрываются.
            let (from, old_end, new_end) = (line_start(text), line_end(&self.text), line_end(text));
            let first = count(&text[..from]);
            let removed = count(&self.text[from..old_end]) + 1;
            let added = text[from..new_end].split('\n').map(estimate);
            self.stack.splice(first..first + removed, added);
        }
        self.starts.clear();
        self.starts.push(0);
        let breaks = text.bytes().enumerate();
        self.starts.extend(
            breaks
                .filter(|(_, byte)| *byte == b'\n')
                .map(|(at, _)| at + 1),
        );
        match self.grammar {
            Some(grammar) if text.len() <= MAX_INKS => self.inks = (grammar.inks)(text),
            Some(_) => self.inks.clear(),
            None => self.fences = fences(text),
        }
        text.clone_into(&mut self.text);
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

#[cfg(test)]
mod tests {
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
