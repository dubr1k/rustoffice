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
                let words = page.ocr.iter().flat_map(|layer| &layer.words);
                let parts = parts.chain(words.map(|word| (&word.text, word.rect)));
                let found = parts.filter(|(text, _)| ro_text::find(text, needle, 0).is_some());
                output.extend(found.map(|(_, rect)| Match::Page(index, rect)));
            }
        }
    }
    output.truncate(LIMIT);
    output
}

/// Выделяет совпадение. Вид сам прокрутит к нему документ.
pub fn select(document: &mut OpenDocument, place: &Match) {
    match (document, place) {
        (OpenDocument::Writer(opened), Match::Text(id, range)) => {
            opened.session.select(Selection::within(*id, range.clone()));
        }
        (OpenDocument::Sheets(opened), Match::Cell(key)) => {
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
        (OpenDocument::Sheets(opened), Match::Cell(key)) => {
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
    for place in places.iter().rev() {
        let result = match (&mut *document, place) {
            (OpenDocument::Writer(opened), Match::Text(id, range)) => {
                let selection = Selection::within(*id, range.clone());
                let edit = opened.session.model().insert_text(&selection, with);
                merge(&mut opened.session, edit, step, language)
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
        count += 1;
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
