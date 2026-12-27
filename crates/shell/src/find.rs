//! Поиск и замена в открытом документе.

use std::ops::Range;

use ro_calc::CellKey;
use ro_documents::OpenDocument;
use ro_i18n::{Language, Localize};
use ro_pdf::Rect;
use ro_session::{MergeKey, Model, Session, Transaction};
use ro_slides::{TextPlace, TextSpan};
use ro_writer::{ParagraphId, Selection};

/// Больше совпадений не собирается: список нужен человеку.
const LIMIT: usize = 10_000;

/// Место совпадения.
#[derive(Debug, Clone, PartialEq)]
pub enum Match {
    Text(ParagraphId, Range<usize>),
    Cell(CellKey),
    /// В отличие от обычного поиска, F7 идёт по словам внутри ячейки.
    CellWord(CellKey, Range<usize>),
    Shape {
        place: TextPlace,
        paragraph: usize,
        range: Range<usize>,
    },
    Source(Range<usize>),
    Page(usize, Rect),
}

/// Что заменяется внутри ячейки. В остальных документах место уже точное.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Needle<'a> {
    Text(&'a str),
    /// Слово целиком и с учётом регистра.
    Word(&'a str),
}

impl Needle<'_> {
    fn places(self, text: &str) -> Vec<Range<usize>> {
        match self {
            Self::Text(needle) => all(text, needle),
            Self::Word(word) => {
                let words = ro_spelling::words(text);
                words.filter(|range| &text[range.clone()] == word).collect()
            }
        }
    }
}

fn all(text: &str, needle: &str) -> Vec<Range<usize>> {
    let mut output = Vec::new();
    let mut from = 0;
    while let Some(range) = ro_text::find(text, needle, from) {
        from = range.end;
        output.push(range);
        if output.len() == LIMIT {
            break;
        }
    }
    output
}

/// Совпадения без учёта регистра в порядке документа. В Sheets проверяется и
/// показанное значение, и формула.
pub fn find(document: &OpenDocument, needle: &str, language: Language) -> Vec<Match> {
    let mut output = Vec::new();
    if needle.is_empty() {
        return output;
    }
    match document {
        OpenDocument::Writer(opened) => {
            for paragraph in opened.session.model().paragraphs() {
                let found = all(paragraph.text(), needle).into_iter();
                let found = found.filter(|range| !paragraph.is_struck(range));
                output.extend(found.map(|range| Match::Text(paragraph.id, range)));
                if output.len() >= LIMIT {
                    break;
                }
            }
        }
        OpenDocument::Sheets(opened) => {
            let book = opened.session.model();
            let has = |text: &str| ro_text::find(text, needle, 0).is_some();
            for data in book.book.sheets() {
                let mut cells: Vec<_> = data.values().map(|(cell, _)| cell).collect();
                cells.sort_by_key(|cell| (cell.row, cell.column));
                let keys = cells.into_iter().map(|cell| CellKey::new(data.id, cell));
                let found = keys.filter(|key| {
                    has(&book.shown(*key, language).text) || has(&book.edit_text(*key, language))
                });
                output.extend(found.take(LIMIT - output.len()).map(Match::Cell));
            }
        }
        OpenDocument::Slides(opened) => {
            for slide in &opened.session.model().slides {
                for (place, text) in slide.texts() {
                    for (paragraph, content) in text.iter().enumerate() {
                        let found = all(&content.text(), needle).into_iter();
                        output.extend(found.map(|range| Match::Shape {
                            place,
                            paragraph,
                            range,
                        }));
                    }
                }
            }
        }
        OpenDocument::Markdown(opened) | OpenDocument::Latex(opened) => {
            let found = all(opened.session.model().text(), needle).into_iter();
            output.extend(found.map(Match::Source));
        }
        OpenDocument::Pdf(opened) => {
            let pages = opened.session.model().pages.iter().enumerate();
            for (index, page) in pages {
                let parts = page.text.iter().filter(|part| !part.is_blank());
                let parts = parts.map(|part| (&part.text, part.rect));
                let found = parts.filter(|(text, _)| ro_text::find(text, needle, 0).is_some());
                output.extend(found.map(|(_, rect)| Match::Page(index, rect)));
                for layer in &page.ocr {
                    for row in layer.words.chunk_by(|a, b| a.line == b.line) {
                        if output.len() >= LIMIT {
                            break;
                        }
                        find_words(row, needle, index, &mut output);
                    }
                }
                if output.len() >= LIMIT {
                    break;
                }
            }
        }
    }
    output.truncate(LIMIT);
    output
}

/// У фразы общая рамка, у одного слова остаётся его собственная область.
fn find_words(row: &[ro_pdf::OcrWord], needle: &str, page: usize, output: &mut Vec<Match>) {
    if !needle.contains(char::is_whitespace) {
        let found = row
            .iter()
            .filter(|word| ro_text::find(&word.text, needle, 0).is_some());
        output.extend(found.map(|word| Match::Page(page, word.rect)));
        return;
    }
    let mut line = String::new();
    let mut spans = Vec::with_capacity(row.len());
    for word in row {
        if !line.is_empty() {
            line.push(' ');
        }
        let start = line.len();
        line.push_str(&word.text);
        spans.push(start..line.len());
    }
    for hit in all(&line, needle) {
        let from = spans.partition_point(|span| span.end <= hit.start);
        let to = spans.partition_point(|span| span.start < hit.end);
        if from < to {
            let rect = row[from..to]
                .iter()
                .map(|word| word.rect)
                .reduce(|a, b| a.union(&b));
            if let Some(rect) = rect {
                output.push(Match::Page(page, rect));
            }
        }
    }
}

/// Выделяет совпадение. Вид сам прокрутит к нему документ.
pub fn select(document: &mut OpenDocument, place: &Match) {
    match (document, place) {
        (OpenDocument::Writer(opened), Match::Text(id, range)) => {
            opened.session.select(Selection::within(*id, range.clone()));
        }
        (OpenDocument::Sheets(opened), Match::Cell(key) | Match::CellWord(key, _)) => {
            opened.session.select(ro_sheets::Selection::cell(*key));
        }
        (
            OpenDocument::Slides(opened),
            Match::Shape {
                place,
                paragraph,
                range,
            },
        ) => {
            let span = TextSpan::within(*paragraph, range.clone());
            opened.session.select(place.selection(Some(span)));
        }
        (OpenDocument::Markdown(opened) | OpenDocument::Latex(opened), Match::Source(range)) => {
            opened.session.select(ro_markdown::Selection {
                anchor: range.start,
                head: range.end,
            });
        }
        (OpenDocument::Pdf(opened), Match::Page(page, rect)) => {
            opened.session.select(ro_pdf::Selection {
                page: *page,
                region: Some(*rect),
                ..Default::default()
            });
        }
        _ => {}
    }
}

/// Номер совпадения, которое выделено сейчас.
pub fn selected(document: &OpenDocument, places: &[Match]) -> Option<usize> {
    places.iter().position(|place| match (document, place) {
        (OpenDocument::Writer(opened), Match::Text(id, range)) => {
            *opened.session.selection() == Selection::within(*id, range.clone())
        }
        (OpenDocument::Sheets(opened), Match::Cell(key) | Match::CellWord(key, _)) => {
            opened.session.selection().key() == *key
        }
        (
            OpenDocument::Slides(opened),
            Match::Shape {
                place,
                paragraph,
                range,
            },
        ) => {
            let span = TextSpan::within(*paragraph, range.clone());
            *opened.session.selection() == place.selection(Some(span))
        }
        (OpenDocument::Markdown(opened) | OpenDocument::Latex(opened), Match::Source(range)) => {
            opened.session.selection().range() == *range
        }
        (OpenDocument::Pdf(opened), Match::Page(page, rect)) => {
            let selection = opened.session.selection();
            selection.page == *page && selection.region == Some(*rect)
        }
        _ => false,
    })
}

/// Заменяет совпадения одним шагом отмены. Возвращает их число.
pub fn replace(
    document: &mut OpenDocument,
    places: &[Match],
    needle: Needle<'_>,
    with: &str,
    language: Language,
) -> Result<usize, String> {
    let mut count = 0;
    // Две замены подряд остаются разными шагами истории.
    let step = MergeKey(u64::MAX / 2 + document.revision().value());
    // С конца документа: прежние места остаются верными.
    let same_cell = |a: &Match, b: &Match| {
        matches!((a,b),
        (Match::CellWord(first, _), Match::CellWord(second, _)) if first == second)
    };
    for group in places.chunk_by(same_cell).rev() {
        let result = match (&mut *document, &group[0]) {
            (OpenDocument::Writer(opened), Match::Text(id, range)) => {
                let selection = Selection::within(*id, range.clone());
                let edit = opened.session.model().insert_text(&selection, with);
                merge(&mut opened.session, edit, step, language)
            }
            (OpenDocument::Sheets(opened), Match::CellWord(key, _)) => {
                // Все диапазоны считаются от исходного текста. Подстановка
                // может сама содержать искомое слово или начинаться с "=".
                let Some(source) = crate::spelling::cell_text(opened.session.model(), *key) else {
                    continue;
                };
                let Needle::Word(word) = needle else { continue };
                let ranges: Vec<_> = group
                    .iter()
                    .filter_map(|place| match place {
                        Match::CellWord(_, r) if source.get(r.clone()) == Some(word) => {
                            Some(r.clone())
                        }
                        _ => None,
                    })
                    .collect();
                if ranges.len() != group.len()
                    || ranges.windows(2).any(|pair| pair[0].end > pair[1].start)
                {
                    continue;
                }
                let text = substitute(&source, &ranges, with);
                let edit = opened
                    .session
                    .model()
                    .set_value(*key, ro_calc::Value::text(&text));
                merge(&mut opened.session, Ok(edit), step, language)
            }
            (OpenDocument::Sheets(opened), Match::Cell(key)) => {
                let source = opened.session.model().edit_text(*key, language);
                // Совпало только показанное значение, например результат формулы.
                let found = needle.places(&source);
                if found.is_empty() {
                    continue;
                }
                let text = substitute(&source, &found, with);
                let edit = opened.session.model().enter(*key, &text, language);
                merge(&mut opened.session, edit, step, language)
            }
            (
                OpenDocument::Slides(opened),
                Match::Shape {
                    place,
                    paragraph,
                    range,
                },
            ) => {
                let model = opened.session.model();
                let edit = model.replace_text(*place, *paragraph, range.clone(), with);
                merge(&mut opened.session, edit, step, language)
            }
            (
                OpenDocument::Markdown(opened) | OpenDocument::Latex(opened),
                Match::Source(range),
            ) => {
                let edit = opened.session.model().replace(range.clone(), with);
                merge(&mut opened.session, Ok(edit), step, language)
            }
            _ => continue,
        };
        if let Err(reason) = result {
            // Замена выполняется целиком или не выполняется вовсе.
            if count > 0 {
                document.undo();
            }
            return Err(reason);
        }
        count += group.len();
    }
    Ok(count)
}

fn substitute(text: &str, places: &[Range<usize>], with: &str) -> String {
    let mut output = String::with_capacity(text.len());
    let mut from = 0;
    for range in places {
        output.push_str(&text[from..range.start]);
        output.push_str(with);
        from = range.end;
    }
    output.push_str(&text[from..]);
    output
}

/// Все замены одного вызова объединяются в один шаг истории.
fn merge<M: Model>(
    session: &mut Session<M>,
    edit: Result<Transaction<M>, M::Error>,
    step: MergeKey,
    language: Language,
) -> Result<(), String>
where
    M::Error: Localize,
{
    let result = edit.and_then(|edit| session.commit_merging(edit, step));
    result.map_err(|error| error.localize(language))
}

#[cfg(test)]
mod ocr_tests {
    use super::*;

    #[test]
    fn search_for_a_corrected_number_and_a_phrase_returns_each_once() {
        let word = |x, text: &str| ro_pdf::OcrWord {
            text: text.into(),
            rect: Rect::new(x, 15., 30., 10.),
            line: 1,
            corrected: true,
            confidence: 90.,
        };
        let row = [word(10., "Итого"), word(50., "106")];
        let mut found = Vec::new();
        find_words(&row, "Итого 106", 0, &mut found);
        assert_eq!(found, [Match::Page(0, Rect::new(10., 15., 70., 10.))]);
        found.clear();
        find_words(&row, "105", 0, &mut found);
        assert!(found.is_empty());
        find_words(&row, "106", 0, &mut found);
        assert_eq!(found, [Match::Page(0, row[1].rect)]);
    }
}
