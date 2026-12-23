//! Заметка Markdown документом Word.
//!
//! Документ собирается теми же операциями, что и в редакторе, и записывается
//! с той же проверкой. Заголовки, списки, таблицы, сноски и формулы остаются
//! правимыми.

mod draft;
mod lists;
mod looks;
mod tables;
mod text;

use ro_documents::{DocumentKind, OpenDocument, OpenOptions};
use ro_i18n::{Language, Phrase};
use ro_markdown::preview;
use ro_tasks::Cancel;
use ro_writer::{NoteKind, OBJECT, Position, WriterTransaction};

use crate::{ExportError, Source};
use draft::{Draft, Later};

/// Файл и признак того, что передано не всё.
pub(crate) fn document(
    source: &Source,
    note: &ro_markdown::Source,
    language: Language,
    cancel: &Cancel,
) -> Result<(Vec<u8>, bool), ExportError> {
    let mut options = OpenOptions::default();
    options.environment.language = language;
    let mut blank = OpenDocument::blank(DocumentKind::Writer, &options)?;
    let mut has_losses = false;
    if let OpenDocument::Writer(opened) = &mut blank {
        let session = &mut opened.session;
        let blocks = preview(note.text());
        let mut draft = Draft::new(source, session.model(), &blocks, language);
        draft.blocks(&blocks);
        let built = draft.finish();
        has_losses = built.has_losses;
        let label = Phrase::new("Экспорт", "Export");
        let edit = WriterTransaction::new(label, built.operations);
        session.commit(edit).map_err(ExportError::Writer)?;
        // Сноски и рисунки ставят операции редактора, когда текст готов:
        // размер рисунка зависит от места.
        let mut last = None;
        let mut shift = 0;
        for (paragraph, offset, later) in built.later {
            cancel.check()?;
            if last.replace(paragraph) != Some(paragraph) {
                shift = 0;
            }
            let at = Position::new(paragraph, offset + shift);
            let model = session.model();
            let edit = match later {
                Later::Note(text) => model.insert_note(at, NoteKind::Footnote, &text),
                Later::Picture(picture, label) => model.insert_picture(
                    at,
                    picture.data,
                    (picture.width, picture.height),
                    picture.orientation,
                    &label,
                ),
            };
            match edit.and_then(|edit| session.commit(edit)) {
                Ok(()) => shift += OBJECT.len_utf8(),
                // Например, рисунок толщиной в точку: остальное важнее.
                Err(_) => has_losses = true,
            }
        }
    }
    cancel.check()?;
    Ok((blank.write()?, has_losses))
}
