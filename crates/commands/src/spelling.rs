//! Ошибки правописания с адресами и подсказками.

use std::collections::HashMap;
use std::ops::Range;

use ro_documents::OpenDocument;
use ro_i18n::Language;
use ro_markdown::Source;
use ro_spelling::{Own, Speller};
use serde_json::Value;

use crate::surface::{context, read};
use crate::{CommandError, Item};

const HINTS: usize = 5;

/// Слово с ошибкой.
#[derive(Debug, Clone, PartialEq)]
pub struct Misspelling {
    pub at: String,
    pub word: String,
    /// Номер этого слова среди таких же в тексте по адресу, с единицы. Его
    /// понимает `replace_text`.
    pub occurrence: usize,
    pub context: String,
}

/// Подсказки к словам. Одинаковые слова ищутся один раз.
#[derive(Default)]
pub struct Hints(HashMap<String, Vec<String>>);

impl Hints {
    pub fn of(&mut self, word: &str) -> Vec<String> {
        let known = self.0.entry(word.to_owned());
        let found = known.or_insert_with(|| Speller::shared().suggest(word, HINTS));
        found.clone()
    }
}

/// Введён ли текст человеком: итоги формул и числа не проверяются.
fn is_text(item: &Item) -> bool {
    let value = item.details.get("value");
    !item.details.contains_key("formula") && value.is_none_or(Value::is_string)
}

/// Обычный текст строк исходника.
struct Prose<'a> {
    source: &'a Source,
    parts: Vec<Range<usize>>,
}

impl Prose<'_> {
    /// Виден ли читателю этот участок строки.
    fn has(&self, line: &str, range: &Range<usize>) -> bool {
        let number = line.parse().ok();
        let Some(line) = number.and_then(|number| self.source.line_range(number)) else {
            return true;
        };
        let place = line.start + range.start..line.start + range.end;
        let index = self.parts.partition_point(|part| part.end < place.end);
        let part = self.parts.get(index);
        part.is_some_and(|part| part.start <= place.start)
            && !ro_documents::is_split(self.source, &place)
    }
}

/// Обходит ошибки документа или его части. Обход прерывает приёмник.
pub fn misspellings(
    document: &OpenDocument,
    at: Option<&str>,
    language: Language,
    accepted: &Own,
    sink: &mut dyn FnMut(Misspelling) -> bool,
) -> Result<(), CommandError> {
    let speller = Speller::shared();
    let prose = match document {
        OpenDocument::Markdown(opened) | OpenDocument::Latex(opened) => {
            let source = opened.session.model();
            Some(Prose {
                source,
                parts: ro_documents::prose(source),
            })
        }
        _ => None,
    };
    read(document, at, language, &mut |item| {
        if !is_text(&item) {
            return true;
        }
        let found = speller.mistakes(&item.text, accepted).into_iter();
        let mut found = found.filter(|range| {
            let prose = prose.as_ref();
            prose.is_none_or(|prose| prose.has(&item.at, range))
        });
        found.all(|range| {
            let word = &item.text[range.clone()];
            sink(Misspelling {
                at: item.at.clone(),
                word: word.to_owned(),
                occurrence: item.text[..range.start].matches(word).count() + 1,
                context: context(&item.text, &range),
            })
        })
    })
}

#[cfg(test)]
mod tests {
    use ro_documents::{DocumentKind, OpenOptions};

    use super::*;

    #[test]
    fn code_is_skipped_and_words_have_addresses() {
        let options = OpenOptions::default();
        let mut document = OpenDocument::blank(DocumentKind::Markdown, &options).unwrap();
        let OpenDocument::Markdown(opened) = &mut document else {
            unreachable!()
        };
        let text = "# Отчёт\n\nпривет превет `превет` превет\n";
        let all = 0..opened.session.model().text().len();
        let edit = opened.session.model().replace(all, text);
        opened.session.commit(edit).unwrap();
        let mut found = Vec::new();
        let own = Own::default();
        misspellings(&document, None, Language::Russian, &own, &mut |one| {
            found.push((one.at, one.word, one.occurrence));
            true
        })
        .unwrap();
        let expected = |occurrence| ("3".to_owned(), "превет".to_owned(), occurrence);
        assert_eq!(found, [expected(1), expected(3)]);
    }
}
