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
pub(crate) fn cell_text(book: &ro_sheets::Workbook, key: CellKey) -> Option<String> {
    let view = book.book.view(key);
    if view.source != ro_calc::ValueSource::Input {
        return None;
    }
    match view.value {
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
                    if !sink(&text, &|range| Match::CellWord(key, range)) {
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
        OpenDocument::Pdf(opened) => {
            for (index, page) in opened.session.model().pages.iter().enumerate() {
                // У строки PDF известна рамка фрагмента, у принятого OCR — слова.
                let parts = page.text.iter().map(|part| (&part.text, part.rect));
                let words = page.ocr.iter().flat_map(|layer| &layer.words);
                let words = words.map(|word| (&word.text, word.rect));
                for (text, rect) in parts.chain(words) {
                    if !page.can_check_text(text, &rect) {
                        continue;
                    }
                    if !sink(text, &|_| Match::Page(index, rect)) {
                        return;
                    }
                }
            }
        }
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
    // В исходном коде вид сам знает положение каретки в проверяемой строке.
    if let OpenDocument::Markdown(opened) = document
        && matches!(opened.session.model().syntax(), ro_source::Syntax::Code(_))
    {
        return None;
    }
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
            place: Match::CellWord(key, range.clone()),
            word: text[range].to_owned(),
        });
    }
    let (word, place) =
        if let OpenDocument::Markdown(opened) | OpenDocument::Latex(opened) = document {
            let source = opened.session.model();
            let text = source.text();
            // Меню работает в кадре. В больших исходниках доступна фоновая F7.
            if text.len() > 1024 * 1024 {
                return None;
            }
            let caret = opened.session.selection().head;
            let part = ro_documents::prose(source)
                .into_iter()
                .find(|part| part.start <= caret && caret <= part.end)?;
            let start = part.start;
            let range =
                words(&text[part]).find(|r| start + r.start <= caret && caret <= start + r.end)?;
            let range = start + range.start..start + range.end;
            (text[range.clone()].to_owned(), Match::Source(range))
        } else {
            let Here { text, caret, name } = at_caret(document)?;
            let range = words(&text).find(|range| range.start <= caret && caret <= range.end)?;
            (text[range.clone()].to_owned(), name(range))
        };
    if speller.is_right(&word) || accepted.has(&word) {
        return None;
    }
    is_checked(document, &place).then_some(Mistake { place, word })
}

#[cfg(test)]
mod tests {
    use ro_documents::{DocumentKind, OpenOptions};
    use ro_i18n::Language;

    use super::*;
    use crate::find::{Needle, replace};

    #[test]
    fn code_corrections_never_rename_variables_and_undo_together() {
        let text = "превет = f'превет {превет}' #превет\r\nprint(превет)";
        let mut document =
            OpenDocument::open_own(text.as_bytes().to_vec(), "py", &OpenOptions::default())
                .unwrap();
        let accepted = Own::default();
        let found = mistakes(&document, &accepted);
        assert_eq!(found.len(), 2);
        assert!(mistake_here(&document, &accepted).is_none());
        crate::find::select(&mut document, &found[1].place);
        assert_eq!(mistake_here(&document, &accepted), Some(found[1].clone()));
        let places: Vec<_> = found.into_iter().map(|one| one.place).collect();
        replace(
            &mut document,
            &places,
            Needle::Word("превет"),
            "привет",
            Language::Russian,
        )
        .unwrap();
        let OpenDocument::Markdown(opened) = &mut document else {
            unreachable!()
        };
        assert_eq!(
            opened.session.model().text(),
            "превет = f'привет {превет}' #привет\r\nprint(превет)"
        );
        assert!(opened.session.undo());
        assert_eq!(opened.session.model().text(), text);
    }

    #[test]
    fn sheets_replaces_one_occurrence_or_all_once_and_keeps_literal_text() {
        let mut document =
            OpenDocument::blank(DocumentKind::Sheets, &OpenOptions::default()).unwrap();
        let OpenDocument::Sheets(opened) = &mut document else {
            unreachable!()
        };
        let key = opened.session.selection().key();
        let edit = opened
            .session
            .model()
            .set_value(key, Value::from("=teh teh"));
        opened.session.commit(edit).unwrap();
        let places: Vec<_> = mistakes(&document, &Own::default())
            .into_iter()
            .map(|one| one.place)
            .collect();
        assert_eq!(places.len(), 2);
        let value = |doc: &OpenDocument| {
            let OpenDocument::Sheets(opened) = doc else {
                unreachable!()
            };
            opened.session.model().book.value(key)
        };
        let word = Needle::Word("teh");
        assert_eq!(
            replace(&mut document, &places[1..], word, "the", Language::English).unwrap(),
            1
        );
        assert_eq!(value(&document), Value::from("=teh the"));
        document.undo();
        assert_eq!(
            replace(&mut document, &places, word, "teh teh", Language::English).unwrap(),
            2
        );
        assert_eq!(value(&document), Value::from("=teh teh teh teh"));
        document.undo();
        assert_eq!(value(&document), Value::from("=teh teh"));
    }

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
