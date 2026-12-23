//! Содержимое абзаца по частям: слова и объекты, которые можно сравнить с
//! другим документом.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;

use ro_difference::{Step, compare, words};

use super::ReadResource;
use crate::{Document, Fragment, InlineObject, NoteKind, OBJECT, ObjectKind, Paragraph};

/// Слово или отпечаток объекта.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) enum Token<'a> {
    Text(&'a str),
    Object(u64),
}

/// Слова и объекты по порядку вместе с их местами.
pub(super) struct Content<'a> {
    pub tokens: Vec<Token<'a>>,
    places: Vec<Range<usize>>,
}

impl<'a> Content<'a> {
    pub fn new(content: &'a Fragment, document: &Document, resource: ReadResource<'_>) -> Self {
        let mut objects = content.objects().iter();
        let mut at = 0;
        let mut output = Self {
            tokens: Vec::new(),
            places: Vec::new(),
        };
        for word in words(content.text()) {
            let place = at..at + word.len();
            at = place.end;
            let token = match word.starts_with(OBJECT) {
                true => Token::Object(
                    objects
                        .next()
                        .map_or(0, |object| print(object, document, resource)),
                ),
                false => Token::Text(word),
            };
            output.tokens.push(token);
            output.places.push(place);
        }
        output
    }

    pub fn of(paragraph: &'a Paragraph, document: &Document, resource: ReadResource<'_>) -> Self {
        Self::new(&paragraph.content, document, resource)
    }

    /// Отпечаток всего содержимого.
    pub fn hash(&self) -> u64 {
        let mut hash = DefaultHasher::new();
        self.tokens.hash(&mut hash);
        hash.finish()
    }

    fn bytes(&self, tokens: &Range<usize>) -> Range<usize> {
        match (
            self.places.get(tokens.start),
            tokens.end.checked_sub(1).and_then(|at| self.places.get(at)),
        ) {
            (Some(first), Some(last)) if !tokens.is_empty() => first.start..last.end,
            (Some(first), _) => first.start..first.start,
            _ => {
                let end = self.places.last().map_or(0, |last| last.end);
                end..end
            }
        }
    }

    /// Отличия от другого содержимого в байтах текста.
    pub fn changes(&self, other: &Content<'_>) -> Vec<Step> {
        let mut output: Vec<Step> = Vec::new();
        for step in smoothed(&self.tokens, compare(&self.tokens, &other.tokens)) {
            output.push(Step {
                old: self.bytes(&step.old),
                new: other.bytes(&step.new),
                is_same: step.is_same,
            });
        }
        output
    }
}

/// Одиночный пробел между двумя заменами не делит фразу на части.
fn smoothed(tokens: &[Token<'_>], steps: Vec<Step>) -> Vec<Step> {
    let mut output: Vec<Step> = Vec::new();
    let mut steps = steps.into_iter().peekable();
    while let Some(step) = steps.next() {
        let is_gap = step.is_same
            && steps.peek().is_some()
            && tokens[step.old.clone()]
                .iter()
                .all(|token| matches!(token, Token::Text(text) if text.trim().is_empty()));
        match output.last_mut() {
            Some(last) if !last.is_same && (is_gap || !step.is_same) => {
                last.old.end = step.old.end;
                last.new.end = step.new.end;
            }
            _ => output.push(step),
        }
    }
    output
}

/// Что отличает объект от других. Номера внутри файла в счёт не идут.
fn print(object: &InlineObject, document: &Document, resource: ReadResource<'_>) -> u64 {
    let mut hash = DefaultHasher::new();
    object.kind.hash(&mut hash);
    match object.kind {
        ObjectKind::Image => match bytes(object, resource) {
            Some(bytes) => bytes.hash(&mut hash),
            None => object.label.hash(&mut hash),
        },
        ObjectKind::Footnote | ObjectKind::Endnote => {
            let note = NoteKind::of(object).and_then(|kind| document.note(kind, &object.label));
            note.map(|note| &note.text).hash(&mut hash);
        }
        // Значение поля меняется само, сравнивается код.
        ObjectKind::Field => match (&object.field, object.number) {
            (Some(field), _) => field.code.trim().hash(&mut hash),
            (None, Some(number)) => format!("{number:?}").hash(&mut hash),
            (None, None) => object.label.hash(&mut hash),
        },
        _ => object.label.hash(&mut hash),
    }
    hash.finish()
}

/// Изображение объекта: новое или из файла.
pub(super) fn bytes(object: &InlineObject, resource: ReadResource<'_>) -> Option<Vec<u8>> {
    match &object.image_data {
        Some(data) => Some(data.to_vec()),
        None => resource(object.resource.as_deref()?),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TextFormat;

    #[test]
    fn a_space_does_not_split_a_phrase() {
        let document = Document::default();
        let (a, b) = ("срок до 5 мая включительно", "срок до 7 июня включительно");
        let part = |text: &str| Fragment::plain(text, TextFormat::default());
        let (old, new) = (part(a), part(b));
        let none = |_: &str| None;
        let old = Content::new(&old, &document, &none);
        let new = Content::new(&new, &document, &none);
        let steps = old.changes(&new);
        assert_eq!(steps.len(), 3, "{steps:?}");
        assert_eq!(&a[steps[1].old.clone()], "5 мая");
        assert_eq!(&b[steps[1].new.clone()], "7 июня");
    }
}
