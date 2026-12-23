use std::ops::Range;

use ro_codecs::Patch;

/// Замены внутри документа. Замена или удаление целого узла поглощает правки
/// внутри него.
#[derive(Default)]
pub(super) struct Edits {
    items: Vec<(Range<usize>, String)>,
}

impl Edits {
    pub fn replace(&mut self, range: Range<usize>, text: impl Into<String>) {
        self.items.push((range, text.into()));
    }

    pub fn insert(&mut self, at: usize, text: impl Into<String>) {
        let text = text.into();
        if !text.is_empty() {
            self.replace(at..at, text);
        }
    }

    pub fn delete(&mut self, range: Range<usize>) {
        self.replace(range, String::new());
    }

    /// Складывает правки в замену исходного текста со смещением.
    pub fn into_patch(self, offset: usize) -> Patch {
        let whole: Vec<Range<usize>> = self
            .items
            .iter()
            .filter(|(range, _)| !range.is_empty())
            .map(|(range, _)| range.clone())
            .collect();
        let mut patch = Patch::new();
        for (index, (range, text)) in self.items.iter().enumerate() {
            let swallowed = whole.iter().any(|outer| {
                outer != range
                    && outer.start <= range.start
                    && range.end <= outer.end
                    // Вставка на границе остаётся.
                    && (!range.is_empty() || (outer.start < range.start && range.end < outer.end))
            });
            let repeated = text.is_empty()
                && self.items[..index]
                    .iter()
                    .any(|(known, text)| known == range && text.is_empty());
            if !swallowed && !repeated {
                patch.replace(range.start - offset..range.end - offset, text.clone());
            }
        }
        patch
    }
}
