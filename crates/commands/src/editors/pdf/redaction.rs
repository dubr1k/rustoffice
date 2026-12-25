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
    matching_lines: Option<&str>,
    white_fill: Option<bool>,
) -> Result<Vec<Change>, CommandError> {
    let model = scratch.model();
    // Прежние отметки применяются вместе с первой же областью.
    let mut changes = match model.redacts {
        true => Vec::new(),
        false => marked(model),
    };
    let white = white_fill.unwrap_or(model.whiteout);
    if model.redacts && white != model.whiteout {
        return Err(CommandError::invalid(&Phrase::new(
            "выберите одну заливку на всю копию",
            "choose one redaction fill for the entire copy",
        )));
    }
    let edit = match (page, area, matching_lines) {
        (None, None, Some(query)) => {
            let edit = model
                .redact_matching_lines(query, white)
                .map_err(|error| message(&error))?;
            for operation in &edit.operations {
                if let ro_pdf::Operation::AddAnnotation {
                    page, annotation, ..
                } = operation
                {
                    changes.push(removed(model, *page, &annotation.rect));
                }
            }
            Ok(edit)
        }
        (None, None, None) => model.apply_redactions_with_fill(white),
        (Some(page), Some(area), None) => {
            let index = page_index(model, page)?;
            let edit = model.redact_with_fill(index, rect(area), Caption::default(), white);
            changes.push(removed(model, index, &rect(area)));
            edit
        }
        _ => {
            return Err(CommandError::invalid(&Phrase::new(
                "укажите либо page и rect вместе, либо matching_lines. Без них применяются отметки, которые уже стоят",
                "specify both page and rect or only matching_lines. With neither, existing marks are applied",
            )));
        }
    };
    scratch.commit(edit.map_err(|error| message(&error))?)?;
    Ok(changes)
}
