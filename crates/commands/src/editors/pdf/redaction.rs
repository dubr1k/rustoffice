//! Безвозвратное удаление областей страницы.

use ro_i18n::Phrase;
use ro_pdf::{AnnotationKind, Caption, Document, Rect};

use super::{message, page_index, rect, sides};
use crate::scratch::Scratch;
use crate::{Change, CommandError};

/// Что исчезнет под отметкой: адрес страницы, текст и место.
fn removed(document: &Document, page: usize, area: &Rect) -> Change {
    Change {
        at: (page + 1).to_string(),
        before: document.pages[page].text_under(area).join("\n"),
        after: String::new(),
        rect: Some(sides(area)),
        ..Change::default()
    }
}

/// Отметки, которые уже стоят в документе.
fn marked(document: &Document) -> Vec<Change> {
    let pages = document.pages.iter().enumerate();
    let marks = pages.flat_map(|(index, page)| {
        let marks = page.annotations.iter();
        let marks = marks.filter(|mark| mark.kind == AnnotationKind::Redaction);
        marks.map(move |mark| removed(document, index, &mark.rect))
    });
    marks.collect()
}

pub(super) fn redact(
    scratch: &mut Scratch<Document>,
    page: Option<usize>,
    area: Option<[f32; 4]>,
) -> Result<Vec<Change>, CommandError> {
    let model = scratch.model();
    // Прежние отметки применяются вместе с первой же областью.
    let mut changes = match model.redacts {
        true => Vec::new(),
        false => marked(model),
    };
    let edit = match (page, area) {
        (None, None) => model.apply_redactions(),
        (Some(page), Some(area)) => {
            let index = page_index(model, page)?;
            let edit = model.redact(index, rect(area), Caption::default());
            changes.push(removed(model, index, &rect(area)));
            edit
        }
        _ => {
            return Err(CommandError::invalid(&Phrase::new(
                "нужны и page, и rect. Без обоих применяются отметки, которые уже стоят",
                "both page and rect are needed. Without both the existing marks are applied",
            )));
        }
    };
    scratch.commit(edit.map_err(|error| message(&error))?)?;
    Ok(changes)
}
