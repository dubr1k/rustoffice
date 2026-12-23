//! Отметки предметного указателя: скрытые поля `XE` в тексте.

use ro_i18n::Phrase;

use super::{Code, block};
use crate::{
    Document, EditError, Fragment, InlineObject, OBJECT, Operation, Paragraph, Position, Selection,
    WriterTransaction,
};

pub(super) const MARK: &str = "XE";

/// Длиннее строка указателя не бывает нужна.
const MAX_TEXT: usize = 400;
const MAX_LEVELS: usize = 9;

/// Новая отметка.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexMark {
    /// Термин. Двоеточие отделяет подчинённый: «Склад:приёмка».
    pub text: String,
    /// Отметить слово во всех абзацах документа, по разу в каждом.
    pub is_everywhere: bool,
}

/// Уровни термина. Двоеточие с обратной чертой остаётся в тексте.
pub(super) fn levels(text: &str) -> Vec<String> {
    let mut output = vec![String::new()];
    let mut symbols = text.chars().peekable();
    while let Some(symbol) = symbols.next() {
        let word = match symbol {
            ':' => {
                output.push(String::new());
                continue;
            }
            '\\' => symbols.next_if_eq(&':').unwrap_or(symbol),
            _ => symbol,
        };
        if let Some(last) = output.last_mut() {
            last.push(word);
        }
    }
    let clean = output.into_iter().map(|word| word.trim().to_owned());
    let mut output: Vec<String> = clean.filter(|word| !word.is_empty()).collect();
    output.truncate(MAX_LEVELS);
    output
}

impl Document {
    /// Отмечает место после выделения или слова у курсора.
    pub fn mark_index(
        &self,
        selection: &Selection,
        mark: &IndexMark,
    ) -> Result<WriterTransaction, EditError> {
        self.check_body()?;
        let text = mark.text.trim();
        let words = levels(text);
        let is_long = text.chars().count() > MAX_TEXT;
        let (Some(last), false) = (words.last(), is_long || text.contains(char::is_control)) else {
            return Err(EditError::Structure(Phrase::new(
                "Термин указателя занимает от 1 до 400 знаков одной строки",
                "An index entry takes 1 to 400 characters on one line",
            )));
        };
        let places: Vec<Position> = match mark.is_everywhere {
            true => {
                let blocks = block::blocks(self);
                let paragraphs = self.paragraphs().iter().enumerate();
                paragraphs
                    .filter(|(index, _)| blocks.iter().all(|block| !block.contains(*index)))
                    .filter_map(|(_, own)| Some(Position::new(own.id, word_end(own, last)?)))
                    .collect()
            }
            false => {
                let (_, end) = self.ordered(&self.commented(selection)?);
                vec![end]
            }
        };
        if places.is_empty() {
            return Err(EditError::Structure(Phrase::new(
                "Такого слова в документе нет",
                "The document does not contain this word",
            )));
        }
        let code = format!("{MARK} {}", Code::quoted(text).replace("\\\\:", "\\:"));
        let mut operations = Vec::new();
        for place in places {
            let content = &self.paragraph(place.paragraph)?.content;
            content.check_range(&(place.offset..place.offset))?;
            let is_same = |object: &InlineObject| object.code() == Some(code.as_str());
            if mark.is_everywhere && content.objects().iter().any(is_same) {
                continue;
            }
            let mut with = Fragment::default();
            let format = crate::commands::typing_format(self, content, place.offset);
            with.push_object(InlineObject::field(code.clone(), ""), format);
            operations.push(Operation::Replace {
                paragraph: place.paragraph,
                range: place.offset..place.offset,
                with,
            });
        }
        let label = Phrase::new("Отметка указателя", "Index entry");
        Ok(WriterTransaction::new(label, operations).select(*selection))
    }

    /// Термины, отмеченные в абзаце, и места отметок.
    pub fn index_marks(&self, paragraph: &Paragraph) -> Vec<(Position, String)> {
        let places = paragraph.text().match_indices(OBJECT);
        let objects = paragraph.content.styled_objects().zip(places);
        objects
            .filter(|((_, format), _)| !crate::review::is_deleted(format))
            .filter_map(|((object, _), (at, _))| {
                let code = Code::parse(object.code()?);
                let word = code.words.first().filter(|_| code.name == MARK)?;
                Some((Position::new(paragraph.id, at), word.clone()))
            })
            .collect()
    }

    /// Снимает отметку, которая стоит в этом месте.
    pub fn unmark_index(&self, at: Position) -> Result<WriterTransaction, EditError> {
        self.check_body()?;
        let marks = self.index_marks(self.paragraph(at.paragraph)?);
        if marks.iter().all(|(known, _)| *known != at) {
            return Err(EditError::UnknownField);
        }
        let range = at.offset..at.offset + OBJECT.len_utf8();
        let edit = self.delete_selection(&Selection::within(at.paragraph, range))?;
        let label = Phrase::new("Удаление отметки указателя", "Remove index entry");
        Ok(WriterTransaction::new(label, edit.operations))
    }
}

/// Конец первого вхождения слова без учёта регистра. Слово не должно быть
/// частью другого.
fn word_end(paragraph: &Paragraph, word: &str) -> Option<usize> {
    let wanted: Vec<char> = word.chars().flat_map(char::to_lowercase).collect();
    let text = paragraph.text();
    let is_letter = |symbol: Option<char>| symbol.is_some_and(char::is_alphanumeric);
    let mut before = None;
    for (start, symbol) in text.char_indices() {
        let previous = before.replace(symbol);
        if is_letter(previous) {
            continue;
        }
        let mut left = wanted.as_slice();
        for (at, symbol) in text[start..].char_indices() {
            let matched = symbol.to_lowercase().all(|own| {
                let is_next = left.first() == Some(&own);
                left = left.get(1..).unwrap_or_default();
                is_next
            });
            if !matched {
                break;
            }
            if left.is_empty() {
                let end = start + at + symbol.len_utf8();
                let is_whole = !is_letter(text[end..].chars().next());
                if is_whole && !paragraph.is_struck(&(start..end)) {
                    return Some(end);
                }
                break;
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_colon_separates_levels() {
        assert_eq!(levels("Склад: приёмка"), ["Склад", "приёмка"]);
        assert_eq!(levels(r"12\:30"), ["12:30"]);
    }
}
