use std::ops::Range;

use ro_i18n::{Language, Localize, localized_error, tr};

use crate::xml::{NodeId, XmlTree, escape_attribute};

/// Набор точечных замен в исходном тексте.
#[derive(Debug, Clone, Default)]
pub struct Patch {
    edits: Vec<Edit>,
}

#[derive(Debug, Clone)]
struct Edit {
    range: Range<usize>,
    text: String,
    order: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PatchError {
    OutOfBounds(Range<usize>),
    Overlap(Range<usize>, Range<usize>),
}

impl Localize for PatchError {
    fn localize(&self, language: Language) -> String {
        match self {
            Self::OutOfBounds(range) => tr!(
                language,
                "замена {range:?} выходит за границы исходных данных",
                "replacement {range:?} is outside the source data"
            ),
            Self::Overlap(a, b) => tr!(
                language,
                "замены {a:?} и {b:?} пересекаются",
                "replacements {a:?} and {b:?} overlap"
            ),
        }
    }
}

localized_error!(PatchError);

impl Patch {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.edits.is_empty()
    }

    pub fn replace(&mut self, range: Range<usize>, text: impl Into<String>) {
        let order = self.edits.len();
        self.edits.push(Edit {
            range,
            text: text.into(),
            order,
        });
    }

    /// Вставки в одну точку сохраняют порядок добавления.
    pub fn insert(&mut self, at: usize, text: impl Into<String>) {
        self.replace(at..at, text);
    }

    pub fn delete(&mut self, range: Range<usize>) {
        self.replace(range, String::new());
    }

    /// Добавляет замены другого набора после своих.
    pub fn append(&mut self, other: Self) {
        for edit in other.edits {
            self.replace(edit.range, edit.text);
        }
    }

    /// Меняет, добавляет или удаляет атрибут без пространства имён.
    pub fn set_attribute(&mut self, tree: &XmlTree, node: NodeId, name: &str, value: Option<&str>) {
        let known = tree
            .attributes(node)
            .into_iter()
            .find(|attribute| attribute.local == name && attribute.namespace.is_empty());
        match (known, value.map(escape_attribute)) {
            (Some(known), Some(value)) => self.replace(known.value_range, value),
            (Some(known), None) => self.delete(known.full_range),
            (None, Some(value)) => {
                let at = tree.span(node).start + 1 + tree.qualified_name(node).len();
                self.insert(at, format!(" {name}=\"{value}\""));
            }
            (None, None) => {}
        }
    }

    /// Применяет замены к части источника и возвращает только её. Замены за
    /// её пределами — ошибка.
    pub fn apply_within(mut self, source: &str, part: Range<usize>) -> Result<String, PatchError> {
        for edit in &mut self.edits {
            if edit.range.start < part.start || edit.range.end > part.end {
                return Err(PatchError::OutOfBounds(edit.range.clone()));
            }
            edit.range = edit.range.start - part.start..edit.range.end - part.start;
        }
        let inside = source.get(part.clone());
        self.apply(inside.ok_or(PatchError::OutOfBounds(part))?)
    }

    pub fn apply(mut self, source: &str) -> Result<String, PatchError> {
        self.edits
            .sort_by_key(|edit| (edit.range.start, edit.range.end, edit.order));
        let added: usize = self.edits.iter().map(|edit| edit.text.len()).sum();
        let mut output = String::with_capacity(source.len() + added);
        let mut position = 0;
        let mut previous = 0..0;
        for edit in &self.edits {
            if edit.range.start < position {
                return Err(PatchError::Overlap(previous, edit.range.clone()));
            }
            let kept = source
                .get(position..edit.range.start)
                .filter(|_| source.get(edit.range.clone()).is_some())
                .ok_or_else(|| PatchError::OutOfBounds(edit.range.clone()))?;
            output.push_str(kept);
            output.push_str(&edit.text);
            position = edit.range.end;
            previous = edit.range.clone();
        }
        output.push_str(&source[position..]);
        Ok(output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn applies_edits_in_source_order() {
        let mut patch = Patch::new();
        patch.replace(4..5, "!");
        patch.insert(0, "<");
        patch.insert(0, "-");
        patch.delete(2..3);
        assert_eq!(patch.apply("ab cde").unwrap(), "<-abc!e");
    }

    #[test]
    fn appended_edits_follow_own() {
        let mut patch = Patch::new();
        patch.insert(1, "1");
        let mut other = Patch::new();
        other.insert(1, "2");
        other.delete(1..2);
        patch.append(other);
        assert_eq!(patch.apply("abc").unwrap(), "a12c");
    }

    #[test]
    fn part_of_the_source_is_patched_alone() {
        let mut patch = Patch::new();
        patch.replace(3..4, "X");
        patch.insert(5, "!");
        assert_eq!(patch.clone().apply_within("abcdefg", 2..5).unwrap(), "cXe!");
        assert!(patch.apply_within("abcdefg", 4..7).is_err());
    }

    #[test]
    fn rejects_overlap_and_bad_boundaries() {
        let mut patch = Patch::new();
        patch.replace(0..3, "x");
        patch.replace(2..4, "y");
        assert!(matches!(
            patch.apply("abcdef"),
            Err(PatchError::Overlap(..))
        ));
        let mut patch = Patch::new();
        patch.replace(1..2, "x");
        assert_eq!(patch.apply("Я"), Err(PatchError::OutOfBounds(1..2)));
    }
}
