//! Ошибки правописания с адресами и подсказками.

use std::collections::HashMap;
use std::ops::Range;

use ro_documents::OpenDocument;
use ro_i18n::Language;
use ro_markdown::Source;
use ro_spelling::{Own, Speller};
use serde_json::Value;

use crate::surface::{Surface, context, read};
use crate::{CommandError, Item};

const HINTS: usize = 5;

/// Берём область из модели: в ответе read координаты округлены до сотых.
fn can_check_pdf(model: &ro_pdf::Document, item: &Item) -> bool {
    if !matches!(item.kind.as_ref(), "text" | "recognized") {
        return true;
    }
    let Some(place) = model.place(&item.at) else {
        return false;
    };
    model
        .pages
        .get(place.page)
        .zip(place.region)
        .is_some_and(|(page, rect)| page.can_check_text(&item.text, &rect))
}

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
    // Заголовок слайда ниже приходит повторно с адресом его фигуры.
    item.kind.as_ref() != "slide"
        && !item.details.contains_key("formula")
        && item
            .details
            .get("value_source")
            .is_none_or(|source| source == "input")
        && value.is_none_or(Value::is_string)
}

/// Строки от read идут подряд, в том числе при запросе диапазона.
/// Переводим их в байты один раз, с учётом CRLF и контекста до диапазона.
struct Prose<'a> {
    source: &'a Source,
    parts: Vec<Range<usize>>,
    lines: std::str::SplitInclusive<'a, char>,
    offset: usize,
    number: usize,
}

impl Prose<'_> {
    fn mistakes(&mut self, item: &Item, speller: &Speller, accepted: &Own) -> Vec<Range<usize>> {
        let Ok(number) = item.at.parse::<usize>() else {
            return Vec::new();
        };
        while self.number < number {
            let Some(line) = self.lines.next() else {
                return Vec::new();
            };
            self.offset += line.len();
            self.number += 1;
        }
        let start = self.offset;
        let end = start + item.text.len();
        let first = self.parts.partition_point(|part| part.end <= start);
        let mut found = Vec::new();
        for part in self.parts[first..]
            .iter()
            .take_while(|part| part.start < end)
        {
            let from = part.start.max(start) - start;
            let to = part.end.min(end) - start;
            for r in speller.mistakes(&item.text[from..to], accepted) {
                let r = from + r.start..from + r.end;
                if !ro_documents::is_split(self.source, &(start + r.start..start + r.end)) {
                    found.push(r);
                }
            }
        }
        found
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
    let mut prose = match document {
        OpenDocument::Markdown(opened) | OpenDocument::Latex(opened) => {
            let source = opened.session.model();
            Some(Prose {
                source,
                parts: ro_documents::prose(source),
                lines: source.text().split_inclusive('\n'),
                offset: 0,
                number: 1,
            })
        }
        _ => None,
    };
    read(document, at, language, &mut |item| {
        if !is_text(&item) {
            return true;
        }
        if let OpenDocument::Pdf(opened) = document
            && !can_check_pdf(opened.session.model(), &item)
        {
            return true;
        }
        let found = match &mut prose {
            Some(prose) => prose.mistakes(&item, speller, accepted),
            None => speller.mistakes(&item.text, accepted),
        };
        found.into_iter().all(|range| {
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
    fn code_spelling_keeps_occurrences_and_lexical_context_when_selecting_lines() {
        let text = "/* мир\r\nпревет */ let превет = \"превет\"; //превет\r\nпревет();";
        let doc = OpenDocument::open_own(text.as_bytes().to_vec(), "rs", &OpenOptions::default())
            .unwrap();
        let mut found = Vec::new();
        misspellings(
            &doc,
            Some("2:3"),
            Language::Russian,
            &Own::default(),
            &mut |one| {
                found.push((one.at, one.word, one.occurrence));
                true
            },
        )
        .unwrap();
        let word = |n| ("2".to_owned(), "превет".to_owned(), n);
        assert_eq!(found, [word(1), word(3), word(4)]);
    }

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
