//! Запись списка литературы: части текста, часть из них курсивом.

/// Части записи и признак курсива.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Entry {
    pub parts: Vec<(String, bool)>,
}

impl Entry {
    pub fn text(&self) -> String {
        self.parts.iter().map(|(text, _)| text.as_str()).collect()
    }

    /// Добавляет часть после разделителя. Пустая часть и её разделитель
    /// пропускаются, повторная точка не ставится.
    pub(super) fn add(&mut self, separator: &str, text: &str, is_italic: bool) {
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        if let Some((last, _)) = self.parts.last() {
            let is_closed = last.ends_with(['.', '?', '!']) && separator.starts_with('.');
            let separator = if is_closed {
                &separator[1..]
            } else {
                separator
            };
            self.parts.push((separator.to_owned(), false));
        }
        self.parts.push((text.to_owned(), is_italic));
    }

    /// Ставит точку в конце.
    pub(super) fn close(mut self) -> Self {
        let last = self.parts.last();
        if last.is_some_and(|(last, _)| !last.ends_with(['.', '?', '!'])) {
            self.parts.push((".".to_owned(), false));
        }
        self
    }
}

/// Диапазон страниц через тире.
pub(super) fn dashed(pages: &str) -> String {
    pages.replace("--", "–").replace('-', "–")
}
