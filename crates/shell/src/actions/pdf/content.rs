//! Правка строк и изображений самой страницы.

use ro_documents::Opened;
use ro_i18n::{Language, Localize};
use ro_pdf::{
    Document, EditError, LineChange, Part, PdfSession, PdfTransaction, Picture, Point, Selection,
};
use ro_pdf_format::PdfFile;
use ro_session::{MergeKey, Session};

use crate::actions::{Action, unsuitable};

/// Действие со строкой или изображением страницы.
#[derive(Debug, Clone, PartialEq)]
pub enum ContentAction {
    /// Текст строки: страница, номер и новый текст. Место задано явно: к концу
    /// набора выделение может уйти к другой строке.
    Text(usize, usize, String),
    /// Выбранные соседние строки образуют один шаг истории.
    Paragraph(usize, ro_pdf::Paragraph<Vec<usize>>, Vec<usize>),
    /// Кегль и цвет выбранной строки.
    Look {
        size: Option<f32>,
        color: Option<[u8; 3]>,
    },
}

/// Относится ли действие к выбранной части страницы.
pub(super) fn is_mine(session: &PdfSession, action: &Action) -> bool {
    match action {
        Action::Content(_) => true,
        Action::PlaceMark { .. } | Action::Delete => session.selection().part.is_some(),
        _ => false,
    }
}

pub(super) fn is_available(session: &PdfSession, action: &Action) -> bool {
    let (model, selection) = (session.model(), session.selection());
    let chosen = selection.part.filter(|part| {
        let page = model.pages.get(selection.page);
        page.is_some_and(|page| page.part_rect(*part).is_some())
    });
    match action {
        Action::Content(ContentAction::Text(page, line, _)) => {
            let page = model.pages.get(*page);
            page.is_some_and(|page| page.part_rect(Part::Line(*line)).is_some())
        }
        Action::Content(ContentAction::Paragraph(page, input, _)) => {
            selection.page == *page
                && matches!(chosen, Some(Part::Line(line)) if input.lines.contains(&line))
        }
        Action::Content(ContentAction::Look { .. }) => matches!(chosen, Some(Part::Line(_))),
        _ => chosen.is_some(),
    }
}

/// Правка и ключ, с которым шаги подряд отменяются вместе.
type Prepared = (PdfTransaction, Option<MergeKey>);

fn prepare(session: &PdfSession, action: &Action) -> Option<Result<Prepared, EditError>> {
    let (document, selection) = (session.model(), *session.selection());
    let page = selection.page;
    let key = |kind: u64, number: usize| {
        let place = (page as u64) << 32 | number as u64 & 0xFFFF_FFFF;
        MergeKey(kind << 58 | place)
    };
    let prepared = match (action, selection.part) {
        (Action::Content(ContentAction::Text(page, line, text)), _) => {
            let change = LineChange {
                text: Some(text.clone()),
                ..LineChange::default()
            };
            (document.change_line(*page, *line, &change), None)
        }
        (Action::Content(ContentAction::Paragraph(at, input, next)), Some(Part::Line(line)))
            if page == *at && input.lines.contains(&line) =>
        {
            (document.change_columns(page, input, next), None)
        }
        (Action::Content(ContentAction::Look { size, color }), Some(Part::Line(line))) => {
            let change = LineChange {
                size: *size,
                color: *color,
                ..LineChange::default()
            };
            // Кегль меняют движением, и это один шаг отмены.
            let key = size.map(|_| key(9, line));
            (document.change_line(page, line, &change), key)
        }
        (Action::PlaceMark { rect, is_step }, Some(part)) => match part {
            Part::Line(line) => {
                let change = LineChange {
                    corner: Some(Point {
                        x: rect.x,
                        y: rect.y,
                    }),
                    ..LineChange::default()
                };
                let key = is_step.then(|| key(10, line));
                (document.change_line(page, line, &change), key)
            }
            Part::Image(image) => {
                let key = is_step.then(|| key(11, image));
                (document.place_image(page, image, *rect), key)
            }
        },
        (Action::Delete, Some(part)) => {
            let edit = document.remove_part(page, part);
            let next = Selection {
                page,
                ..Selection::default()
            };
            (edit.map(|edit| edit.select(next)), None)
        }
        _ => return None,
    };
    let (edit, key) = prepared;
    Some(edit.map(|edit| (edit, key)))
}

pub(super) fn run(
    opened: &mut Opened<PdfFile, Document>,
    action: &Action,
    language: Language,
) -> Result<(), String> {
    let prepared = prepare(&opened.session, action).ok_or_else(|| unsuitable(language))?;
    let (edit, key) = prepared.map_err(|error| error.localize(language))?;
    commit(opened, edit, key, language)
}

/// Кладёт другое изображение на место прежнего.
pub(super) fn swap(
    opened: &mut Opened<PdfFile, Document>,
    (page, image): (usize, usize),
    picture: Picture,
    area: Option<ro_pdf::Rect>,
    language: Language,
) -> Result<(), String> {
    let edit = opened
        .session
        .model()
        .swap_image(page, image, picture, area);
    let edit = edit.map_err(|error| error.localize(language))?;
    commit(opened, edit, None, language)
}

/// Правка входит в документ, только если её удастся записать в файл.
fn commit(
    opened: &mut Opened<PdfFile, Document>,
    edit: PdfTransaction,
    key: Option<MergeKey>,
    language: Language,
) -> Result<(), String> {
    let mut trial = Session::new(opened.session.model().clone());
    let done = trial.commit(edit.clone());
    done.map_err(|error| error.localize(language))?;
    let was = &opened.session.model().pages;
    let changed = trial.model().pages.iter().zip(was);
    for (page, _) in changed.filter(|(page, was)| page != was) {
        let checked = opened.file.check(page);
        checked.map_err(|error| error.localize(language))?;
    }
    let done = match key {
        Some(key) => opened.session.commit_merging(edit, key),
        None => opened.session.commit(edit),
    };
    done.map_err(|error| error.localize(language))
}
