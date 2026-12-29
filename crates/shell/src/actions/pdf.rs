//! Действия на странице PDF и с самими страницами.

mod content;

use std::ops::Range;
use std::sync::Arc;

use ro_documents::{OpenDocument, Opened};
use ro_i18n::{Language, Localize, tr};
use ro_pdf::{
    AnnotationId, Body, BookmarkId, BookmarkStep, Caption, Document, EditError, Import, Ink,
    PdfSession, PdfTransaction, Picture, Rect, Selection,
};
use ro_pdf_format::PdfFile;
use ro_session::MergeKey;

use super::{Action, unsuitable};

pub use content::ContentAction;

/// Подпись новых пометок. Имя пользователя системы в файл не попадает.
fn signature(author: &str) -> &str {
    match author.trim() {
        "" => "RustOffice",
        name => name,
    }
}

/// Действие со страницами. Без явного диапазона — с выделенными.
#[derive(Debug, Clone, PartialEq)]
pub enum PageAction {
    /// Поворот на четверти по часовой стрелке.
    Turn(u8),
    /// На место раньше или позже.
    Shift(isize),
    /// Страницы диапазона встают так, что первая оказывается на этом месте.
    Move(Range<usize>, usize),
    /// Отмеченные в панели страницы в порядке документа.
    Duplicate(Vec<usize>),
    TurnMarked(Vec<usize>),
    RemoveMarked(Vec<usize>),
    /// Одна пометка FreeText на каждую страницу диапазона.
    Labels(Range<usize>, ro_pdf::PageLabel),
    MarkLines(String),
    /// Обратный порядок внутри выделения, без удаления соседних страниц.
    Reverse,
    Remove,
    /// Пустая страница после выделенных.
    AddBlank,
}

/// Линия пера на странице.
#[derive(Debug, Clone, PartialEq)]
pub struct PenLine {
    pub page: usize,
    pub ink: Ink,
    pub color: [u8; 3],
    /// Дописать к выбранному рисунку, если он нарисован таким же пером.
    pub is_more: bool,
}

/// Ластик не должен удалять выделенную страницу или соседнюю пометку.
fn erasable(document: &Document, page: usize, id: AnnotationId) -> bool {
    document.pages.get(page).is_some_and(|sheet| {
        sheet.annotations.iter().any(|a| {
            a.id == id && a.kind == ro_pdf::AnnotationKind::Ink && matches!(a.body, Body::Ink(_))
        })
    })
}

/// Рисунок, к которому можно дописать линию.
fn unfinished(session: &PdfSession, line: &PenLine) -> Option<AnnotationId> {
    let id = session.selection().annotation.filter(|_| line.is_more)?;
    let mut known = session.model().pages.get(line.page)?.annotations.iter();
    let mark = known.find(|mark| mark.id == id)?;
    let is_same = match &mark.body {
        Body::Ink(ink) => {
            ink.width == line.ink.width
                && ink.opacity == line.ink.opacity
                && mark.color == line.color
        }
        _ => false,
    };
    (is_same && mark.origin.is_none()).then_some(id)
}

/// Действие с закладками. Место берётся из выделения: область или страница.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BookmarkAction {
    /// Новая закладка следом за указанной или в конце списка.
    Add(Option<BookmarkId>),
    Rename(BookmarkId, String),
    Aim(BookmarkId),
    Step(BookmarkId, BookmarkStep),
    Remove(BookmarkId),
}

/// Название новой закладки: начало выделенного текста или номер страницы.
fn bookmark_title(session: &PdfSession, language: Language) -> String {
    const LENGTH: usize = 80;
    let selection = session.selection();
    let text = selection.region.map(|_| copy(session)).unwrap_or_default();
    let line = text.lines().map(str::trim).find(|line| !line.is_empty());
    match line {
        Some(line) => line.chars().take(LENGTH).collect(),
        None => {
            let number = selection.page + 1;
            tr!(language, "Страница {number}", "Page {number}")
        }
    }
}

/// Новое место выделенных страниц. `None` — двигать некуда.
fn shifted(session: &PdfSession, step: isize) -> Option<usize> {
    let pages = session.selection().pages();
    let to = pages.start.checked_add_signed(step)?;
    (to + pages.len() <= session.model().pages.len()).then_some(to)
}

/// Вставляет страницы других файлов одним шагом отмены.
pub fn insert_pages(
    document: &mut OpenDocument,
    at: usize,
    sources: Vec<Arc<Import>>,
    language: Language,
) -> Result<(), String> {
    let all = |source: Arc<Import>| {
        let pages = (0..source.pages.len()).collect();
        (source, pages)
    };
    let sources: Vec<_> = sources.into_iter().map(all).collect();
    insert_selected_pages(document, at, &sources, language)
}

/// Один шаг отмены для выбранных страниц из всех источников.
pub fn insert_selected_pages(
    document: &mut OpenDocument,
    at: usize,
    sources: &[(Arc<Import>, Vec<usize>)],
    language: Language,
) -> Result<(), String> {
    let OpenDocument::Pdf(opened) = document else {
        return Err(unsuitable(language));
    };
    let edit = opened.session.model().import_pages(at, sources);
    commit(&mut opened.session, edit, language)
}

pub(super) fn run(
    opened: &mut Opened<PdfFile, Document>,
    action: &Action,
    language: Language,
    author: &str,
) -> Result<(), String> {
    let author = signature(author);
    if content::is_mine(&opened.session, action) {
        return content::run(opened, action, language);
    }
    let session = &mut opened.session;
    let document = session.model();
    let selection = *session.selection();
    if let Action::PickPdfLink(index) = action {
        let region = document
            .pages
            .get(selection.page)
            .and_then(|page| page.links.get(*index))
            .map(|link| link.rect)
            .ok_or_else(|| unsuitable(language))?;
        session.select(Selection {
            page: selection.page,
            region: Some(region),
            ..Selection::default()
        });
        return Ok(());
    }
    if *action == Action::SelectAll {
        // Без указателя область страницы можно выделить только целиком.
        let page = document.page(selection.page);
        let page = page.map_err(|error| error.localize(language))?;
        let region = Some(page.bounds());
        session.select(Selection {
            page: selection.page,
            region,
            ..Selection::default()
        });
        return Ok(());
    }
    let transaction = match (action, selection.region, selection.annotation) {
        (Action::PdfLink(edit), ..) => document.edit_link(selection.page, edit.clone()),
        (Action::Annotate(kind), Some(region), _) => {
            document.annotate(selection.page, *kind, region, "", author)
        }
        (Action::NoteText(text), _, Some(id)) => {
            // Набор одной пометки отменяется одним шагом.
            let key = MergeKey((selection.page as u64) << 32 | u64::from(id.0));
            let edit = document.set_contents(selection.page, id, text);
            let result = edit.and_then(|edit| session.commit_merging(edit, key));
            return result.map_err(|error| error.localize(language));
        }
        (Action::MarkStyle(style), _, Some(id)) => {
            // Кегль меняют движением, и это один шаг отмены.
            let key = MergeKey(1 << 62 | (selection.page as u64) << 32 | u64::from(id.0));
            let edit = document.restyle(selection.page, id, *style);
            let result = edit.and_then(|edit| session.commit_merging(edit, key));
            return result.map_err(|error| error.localize(language));
        }
        (Action::PlaceMark { rect, is_step }, _, Some(id)) => {
            let edit = document.place_annotation(selection.page, id, *rect);
            if *is_step {
                let key = MergeKey(1 << 61 | (selection.page as u64) << 32 | u64::from(id.0));
                let result = edit.and_then(|edit| session.commit_merging(edit, key));
                return result.map_err(|error| error.localize(language));
            }
            edit
        }
        (Action::OcrWord([page, layer, word], text), ..) => {
            document.correct_word(*page, *layer, *word, text)
        }
        (Action::FillField(id, value), ..) => document.fill_field(*id, value.clone()),
        (Action::EraseInk(page, id), ..) if erasable(document, *page, *id) => {
            document.remove_annotation(*page, *id).map(|tx| {
                tx.select(Selection {
                    page: *page,
                    ..Selection::default()
                })
            })
        }
        (Action::MarkDimension(page, dimension), ..) if *page == selection.page => {
            document.add_dimension(*page, dimension, author)
        }
        (Action::Draw(line), ..) => match unfinished(session, line) {
            Some(id) => document.draw_more(line.page, id, line.ink.clone()),
            None => {
                let caption = Caption {
                    contents: "",
                    author,
                };
                document.draw(line.page, line.ink.clone(), line.color, caption)
            }
        },
        (Action::Bookmark(action), ..) => {
            let place = (selection.page, selection.top());
            match action {
                BookmarkAction::Add(after) => {
                    let title = bookmark_title(session, language);
                    document.add_bookmark(&title, place, *after, None)
                }
                BookmarkAction::Rename(id, title) => {
                    // Набор одного названия отменяется одним шагом.
                    let key = MergeKey(1 << 63 | u64::from(id.0));
                    let edit = document.rename_bookmark(*id, title);
                    let result = edit.and_then(|edit| session.commit_merging(edit, key));
                    return result.map_err(|error| error.localize(language));
                }
                BookmarkAction::Aim(id) => document.aim_bookmark(*id, place.0, place.1),
                BookmarkAction::Step(id, step) => document.step_bookmark(*id, *step),
                BookmarkAction::Remove(id) => document.remove_bookmark(*id),
            }
        }
        (Action::Delete, _, Some(id)) => document.remove_annotation(selection.page, id),
        // Одну страницу клавиша Delete не удаляет: нажать её легко случайно.
        (Action::Delete, ..) if selection.extent > 0 => document.remove_pages(selection.pages()),
        (Action::Page(action), ..) => {
            let pages = selection.pages();
            match action {
                PageAction::Turn(quarters) => document.turn_pages(pages, *quarters),
                PageAction::Shift(step) => match shifted(session, *step) {
                    Some(to) => document.move_pages(pages, to),
                    None => return Err(unsuitable(language)),
                },
                PageAction::Move(pages, to) => document.move_pages(pages.clone(), *to),
                PageAction::Duplicate(marked) => opened.file.duplicate_pages(document, marked),
                PageAction::TurnMarked(marked) => {
                    let mut turns = marked.iter().copied();
                    let Some(first) = turns.next() else {
                        return Err(unsuitable(language));
                    };
                    let mut edit = document
                        .turn_pages(first..first.saturating_add(1), 1)
                        .map_err(|error| error.localize(language))?;
                    for page in turns {
                        let step = document
                            .turn_pages(page..page.saturating_add(1), 1)
                            .map_err(|error| error.localize(language))?;
                        edit.operations.extend(step.operations);
                    }
                    Ok(edit)
                }
                PageAction::RemoveMarked(marked) => {
                    if marked.is_empty()
                        || marked.windows(2).any(|p| p[0] >= p[1])
                        || marked.last().is_some_and(|p| *p >= document.pages.len())
                    {
                        return Err(unsuitable(language));
                    }
                    let keep: Vec<_> = (0..document.pages.len())
                        .filter(|page| marked.binary_search(page).is_err())
                        .collect();
                    document.keep_pages(&keep)
                }
                PageAction::Labels(pages, label) => document.add_page_labels(pages.clone(), label),
                PageAction::MarkLines(query) => document.mark_matching_lines(query),
                PageAction::Reverse => {
                    let mut order: Vec<_> = (0..document.pages.len()).collect();
                    let Some(range) = order.get_mut(pages.clone()).filter(|range| range.len() > 1)
                    else {
                        return Err(unsuitable(language));
                    };
                    range.reverse();
                    document
                        .keep_pages(&order)
                        .map(|edit| edit.select(Selection::of_pages(pages)))
                }
                PageAction::Remove => document.remove_pages(pages),
                PageAction::AddBlank => document.add_page(pages.end, None),
            }
        }
        _ => return Err(unsuitable(language)),
    };
    commit(session, transaction, language)
}

fn commit(
    session: &mut PdfSession,
    transaction: Result<PdfTransaction, EditError>,
    language: Language,
) -> Result<(), String> {
    let result = transaction.and_then(|transaction| session.commit(transaction));
    result.map_err(|error| error.localize(language))
}

pub(super) fn insert_picture(
    session: &mut PdfSession,
    page: usize,
    area: Option<Rect>,
    picture: Picture,
    language: Language,
    author: &str,
) -> Result<(), String> {
    let document = session.model();
    let transaction = document.insert_picture(page, area, picture, "", signature(author));
    commit(session, transaction, language)
}

pub(super) fn replace_picture(
    session: &mut PdfSession,
    page: usize,
    id: AnnotationId,
    picture: Picture,
    area: Option<Rect>,
    language: Language,
) -> Result<(), String> {
    let transaction = session.model().replace_picture(page, id, picture, area);
    commit(session, transaction, language)
}

/// Заменяет изображение самой страницы.
pub(super) fn swap_image(
    opened: &mut Opened<PdfFile, Document>,
    place: (usize, usize),
    picture: Picture,
    area: Option<Rect>,
    language: Language,
) -> Result<(), String> {
    content::swap(opened, place, picture, area, language)
}

pub(super) fn is_available(session: &PdfSession, action: &Action) -> bool {
    if content::is_mine(session, action) {
        return content::is_available(session, action);
    }
    let selection = session.selection();
    match action {
        Action::PickPdfLink(index) => session
            .model()
            .pages
            .get(selection.page)
            .is_some_and(|page| *index < page.links.len()),
        Action::PdfLink(_) => selection.page < session.model().pages.len(),
        Action::Annotate(_) => selection.region.is_some(),
        Action::NoteText(_) | Action::MarkStyle(_) | Action::PlaceMark { .. } => {
            selection.annotation.is_some()
        }
        Action::FillField(id, _) => session.model().field(*id).is_some(),
        Action::OcrWord([page, layer, word], _) => {
            let page = session.model().pages.get(*page);
            let layer = page.and_then(|page| page.ocr.get(*layer));
            layer.is_some_and(|layer| *word < layer.words.len())
        }
        Action::EraseInk(page, id) => erasable(session.model(), *page, *id),
        Action::MarkDimension(page, dimension) => {
            *page == selection.page
                && session
                    .model()
                    .pages
                    .get(*page)
                    .is_some_and(|sheet| dimension.applies_to(sheet))
        }
        Action::Draw(line) => line.page < session.model().pages.len(),
        Action::Delete => {
            let pages =
                selection.extent > 0 && selection.pages().len() < session.model().pages.len();
            selection.annotation.is_some() || pages
        }
        Action::Page(action) => {
            let count = session.model().pages.len();
            match action {
                PageAction::Shift(step) => shifted(session, *step).is_some(),
                PageAction::Labels(range, _) => !range.is_empty() && range.end <= count,
                PageAction::Reverse => selection.extent > 0 && selection.pages().end <= count,
                PageAction::Remove => selection.pages().len() < count,
                _ => count > 0,
            }
        }
        Action::Bookmark(_) => {
            let model = session.model();
            !model.has_broken_bookmarks && !model.pages.is_empty()
        }
        Action::SelectAll => !session.model().pages.is_empty(),
        _ => false,
    }
}

/// Вставку текста можно отменить, как обычное добавление надписи.
pub fn paste_pdf_text(
    document: &mut OpenDocument,
    current: Option<usize>,
    text: &str,
    language: Language,
    author: &str,
) -> Result<(), String> {
    if let Some(reason) = document.read_only() {
        return Err(reason.get(language).to_owned());
    }
    let OpenDocument::Pdf(opened) = document else {
        return Err(unsuitable(language));
    };
    if text.is_empty() {
        return Ok(());
    }
    let session = &mut opened.session;
    let selection = session.selection();
    let index = current.unwrap_or(selection.page);
    let model = session.model();
    let page = model.page(index).map_err(|e| e.localize(language))?;
    let area = selection
        .region
        .filter(|_| selection.page == index)
        .unwrap_or_else(|| {
            let b = page.bounds();
            Rect::new(b.width * 0.1, b.height * 0.4, b.width * 0.8, b.height * 0.2)
        });
    let edit = model.annotate(
        index,
        ro_pdf::AnnotationKind::TextBox,
        area,
        text,
        signature(author),
    );
    commit(session, edit, language)
}

/// Текст выбранного объекта или области. Только без выделения — вся страница.
pub(super) fn copy(session: &PdfSession) -> String {
    let selection = session.selection();
    let Ok(page) = session.model().page(selection.page) else {
        return String::new();
    };
    if let Some(part) = selection.part {
        return match part {
            ro_pdf::Part::Line(n) => page
                .text
                .get(n)
                .map(|line| line.text.trim().to_owned())
                .unwrap_or_default(),
            ro_pdf::Part::Image(_) => String::new(),
        };
    }
    if let Some(id) = selection.annotation {
        return page
            .annotations
            .iter()
            .find(|mark| mark.id == id && mark.kind != ro_pdf::AnnotationKind::Stamp)
            .map(|mark| mark.contents.clone())
            .unwrap_or_default();
    }
    let Some(region) = selection.region else {
        return page.plain_text();
    };
    let center = |rect: &Rect| ro_pdf::Point {
        x: rect.x + rect.width / 2.0,
        y: rect.y + rect.height / 2.0,
    };
    let own = page.text.iter().filter(|part| !part.is_blank());
    let own = own.map(|part| (&part.text, &part.rect));
    let words = page.ocr.iter().flat_map(|layer| &layer.words);
    let recognized = words.map(|word| (&word.text, &word.rect));
    let mut output = String::new();
    let mut last: Option<Rect> = None;
    for (text, rect) in own.chain(recognized) {
        if !region.contains(center(rect)) {
            continue;
        }
        if let Some(last) = last {
            let is_same_line = (center(&last).y - center(rect).y).abs() < rect.height * 0.6;
            output.push(if is_same_line { ' ' } else { '\n' });
        }
        output.push_str(text.trim());
        last = Some(*rect);
    }
    output
}
