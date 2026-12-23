//! Ошибки правописания в открытом документе.

use std::ops::Range;

use ro_calc::{CellKey, Value};
use ro_documents::OpenDocument;
use ro_spelling::{Own, Speller, words};
use ro_writer::Position;

use crate::find::Match;

/// Больше ошибок не собирается: список нужен человеку.
const LIMIT: usize = 10_000;

/// Слово с ошибкой и его место.
#[derive(Debug, Clone, PartialEq)]
pub struct Mistake {
    pub place: Match,
    pub word: String,
}

/// Называет место документа по диапазону внутри текста.
type Name<'a> = dyn Fn(Range<usize>) -> Match + 'a;

/// Текст, в котором стоит курсор.
struct Here {
    text: String,
    caret: usize,
    name: Box<Name<'static>>,
}

/// Текст ячейки, который ввёл человек. Итог формулы правят в самой формуле.
fn cell_text(book: &ro_sheets::Workbook, key: CellKey) -> Option<String> {
    if book.book.formula(key).is_some() {
        return None;
    }
    match book.book.value(key) {
        Value::Text(text) => Some(text.to_string()),
        _ => None,
    }
}

/// Отдаёт проверяемые тексты по порядку документа. `sink` получает текст и
/// способ назвать место в нём. `false` останавливает обход.
fn visit(document: &OpenDocument, sink: &mut dyn FnMut(&str, &Name<'_>) -> bool) {
    match document {
        OpenDocument::Writer(opened) => {
            for paragraph in opened.session.model().paragraphs() {
                let id = paragraph.id;
                if !sink(paragraph.text(), &|range| Match::Text(id, range)) {
                    return;
                }
            }
        }
        OpenDocument::Sheets(opened) => {
            let book = opened.session.model();
            for data in book.book.sheets() {
                let mut cells: Vec<_> = data.values().map(|(cell, _)| cell).collect();
                cells.sort_by_key(|cell| (cell.row, cell.column));
                for key in cells.into_iter().map(|cell| CellKey::new(data.id, cell)) {
                    let Some(text) = cell_text(book, key) else {
                        continue;
                    };
                    if !sink(&text, &|_| Match::Cell(key)) {
                        return;
                    }
                }
            }
        }
        OpenDocument::Slides(opened) => {
            for slide in &opened.session.model().slides {
                for (place, text) in slide.texts() {
                    for (paragraph, content) in text.iter().enumerate() {
                        let name = |range| Match::Shape {
                            place,
                            paragraph,
                            range,
                        };
                        if !sink(&content.text(), &name) {
                            return;
                        }
                    }
                }
            }
        }
        OpenDocument::Markdown(opened) | OpenDocument::Latex(opened) => {
            let source = opened.session.model();
            for part in ro_documents::prose(source) {
                let start = part.start;
                let name =
                    |range: Range<usize>| Match::Source(start + range.start..start + range.end);
                if !sink(&source.text()[part], &name) {
                    return;
                }
            }
        }
        // Текст страниц PDF пока только показывается.
        OpenDocument::Pdf(_) => {}
    }
}

/// Стоит ли проверять это место: удалённый исправлением текст и слова,
/// разделённые разметкой, пропускаются.
fn is_checked(document: &OpenDocument, place: &Match) -> bool {
    match (document, place) {
        (OpenDocument::Writer(opened), Match::Text(id, range)) => {
            let paragraph = opened.session.model().paragraph(*id);
            paragraph.is_ok_and(|paragraph| !paragraph.is_struck(range))
        }
        (OpenDocument::Markdown(opened) | OpenDocument::Latex(opened), Match::Source(range)) => {
            !ro_documents::is_split(opened.session.model(), range)
        }
        _ => true,
    }
}

/// Все ошибки документа. Словари к этому времени могут быть не разобраны,
/// поэтому вызывать нужно не из потока интерфейса.
pub fn mistakes(document: &OpenDocument, accepted: &Own) -> Vec<Mistake> {
    let speller = Speller::shared();
    let mut output = Vec::new();
    visit(document, &mut |text, name| {
        for range in speller.mistakes(text, accepted) {
            let word = text[range.clone()].to_owned();
            let place = name(range);
            if is_checked(document, &place) {
                output.push(Mistake { place, word });
            }
        }
        output.len() < LIMIT
    });
    output.truncate(LIMIT);
    output
}

fn at_caret(document: &OpenDocument) -> Option<Here> {
    match document {
        OpenDocument::Writer(opened) => {
            let Position { paragraph, offset } = opened.session.selection().head;
            let text = opened.session.model().paragraph(paragraph).ok()?;
            let text = text.text().to_owned();
            let name = move |range| Match::Text(paragraph, range);
            Some(Here {
                text,
                caret: offset,
                name: Box::new(name),
            })
        }
        OpenDocument::Slides(opened) => {
            let selection = opened.session.selection();
            let head = selection.text.as_ref()?.head;
            let slide = opened.session.model().slide(selection.slide).ok()?;
            let mut texts = slide.texts();
            let (place, text) = texts.find(|(place, _)| {
                Some(place.shape) == selection.shape && place.cell == selection.cell
            })?;
            let text = text.get(head.paragraph)?.text();
            let name = move |range| Match::Shape {
                place,
                paragraph: head.paragraph,
                range,
            };
            Some(Here {
                text,
                caret: head.offset,
                name: Box::new(name),
            })
        }
        OpenDocument::Markdown(opened) | OpenDocument::Latex(opened) => {
            let source = opened.session.model();
            let head = opened.session.selection().head;
            let line = source.line_range(source.line_of(head))?;
            let start = line.start;
            let text = source.text()[line].to_owned();
            let name =
                move |range: Range<usize>| Match::Source(start + range.start..start + range.end);
            let caret = head.checked_sub(start)?;
            Some(Here {
                text,
                caret,
                name: Box::new(name),
            })
        }
        OpenDocument::Sheets(_) | OpenDocument::Pdf(_) => None,
    }
}

/// Слово, в конце которого стоит курсор: его, возможно, ещё набирают.
pub fn unfinished(document: &OpenDocument) -> Option<String> {
    let Here { text, caret, .. } = at_caret(document)?;
    let range = words(&text).find(|range| range.end == caret)?;
    Some(text[range].to_owned())
}

/// Ошибка под курсором или в выбранной ячейке, если словари уже готовы.
pub fn mistake_here(document: &OpenDocument, accepted: &Own) -> Option<Mistake> {
    let speller = Speller::ready()?;
    if let OpenDocument::Sheets(opened) = document {
        let key = opened.session.selection().key();
        let text = cell_text(opened.session.model(), key)?;
        let range = speller.mistakes(&text, accepted).into_iter().next()?;
        return Some(Mistake {
            place: Match::Cell(key),
            word: text[range].to_owned(),
        });
    }
    let Here { text, caret, name } = at_caret(document)?;
    let range = words(&text).find(|range| range.start <= caret && caret <= range.end)?;
    let word = &text[range.clone()];
    if speller.is_right(word) || accepted.has(word) {
        return None;
    }
    let place = name(range.clone());
    if let (OpenDocument::Markdown(opened) | OpenDocument::Latex(opened), Match::Source(range)) =
        (document, &place)
    {
        let prose = ro_documents::prose(opened.session.model());
        let is_prose = prose
            .iter()
            .any(|part| part.start <= range.start && range.end <= part.end);
        if !is_prose {
            return None;
        }
    }
    is_checked(document, &place).then(|| Mistake {
        place,
        word: word.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use ro_documents::{DocumentKind, OpenOptions};
    use ro_i18n::Language;

    use super::*;
    use crate::find::{Needle, replace};

    #[test]
    fn mistake_is_replaced_as_a_word() {
        let options = OpenOptions::default();
        let mut document = OpenDocument::blank(DocumentKind::Sheets, &options).unwrap();
        let OpenDocument::Sheets(opened) = &mut document else {
            unreachable!()
        };
        let key = opened.session.selection().key();
        let edit = opened.session.model();
        let edit = edit.enter(key, "превет и превета", Language::Russian);
        opened.session.commit(edit.unwrap()).unwrap();
        let found = mistakes(&document, &Own::default());
        assert_eq!(found[0].word, "превет");
        let needle = Needle::Word("превет");
        let places = [found[0].place.clone()];
        replace(&mut document, &places, needle, "привет", Language::Russian).unwrap();
        let OpenDocument::Sheets(opened) = &document else {
            unreachable!()
        };
        let text = opened.session.model().edit_text(key, Language::Russian);
        assert_eq!(text, "привет и превета");
    }
}
