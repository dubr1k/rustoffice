//! Перенос содержимого между редакторами: выделение становится общим
//! фрагментом, а фрагмент вставляется операциями редактора одним шагом
//! отмены.

mod latex;
mod markdown;
mod sheets;
mod slides;
mod steps;
mod writer;

use ro_documents::OpenDocument;
use ro_excerpt::Excerpt;
use ro_i18n::{Language, Localize, Phrase};

const LABEL: Phrase = Phrase::new("Вставка", "Paste");

/// Выделенное вместе с оформлением. `None` — копировать нечего или хватит
/// обычного текста.
pub fn copy(document: &OpenDocument, language: Language) -> Option<Excerpt> {
    let excerpt = match document {
        OpenDocument::Writer(opened) => {
            let file = |name: &str| opened.file.resource(name).map(<[u8]>::to_vec);
            writer::copy(&opened.session, &file)
        }
        OpenDocument::Sheets(opened) => sheets::copy(&opened.session, language)?,
        OpenDocument::Slides(opened) => {
            let file = |name: &str| opened.file.resource(name).map(<[u8]>::to_vec);
            slides::copy(&opened.session, &file)?
        }
        OpenDocument::Markdown(opened) => {
            let session = &opened.session;
            markdown::copy(&session.model().text()[session.selection().range()])
        }
        // Разметка LaTeX переходит обычным текстом.
        OpenDocument::Latex(_) | OpenDocument::Pdf(_) => return None,
    };
    (!excerpt.is_empty()).then_some(excerpt)
}

/// Вставляет фрагмент вместо выделения. Возвращает, сколько рисунков этот
/// редактор здесь принять не может.
pub fn paste(
    document: &mut OpenDocument,
    excerpt: &Excerpt,
    language: Language,
) -> Result<usize, String> {
    match document {
        OpenDocument::Writer(opened) => {
            let result = writer::paste(&mut opened.session, excerpt);
            result.map_err(|error| error.localize(language))
        }
        OpenDocument::Sheets(opened) => {
            let result = sheets::paste(&mut opened.session, excerpt, language);
            result.map_err(|error| error.localize(language))
        }
        OpenDocument::Slides(opened) => slides::paste(&mut opened.session, excerpt, language),
        OpenDocument::Markdown(opened) => {
            let result = markdown::paste(&mut opened.session, excerpt);
            result.map_err(|error| error.localize(language))
        }
        OpenDocument::Latex(opened) => {
            let result = latex::paste(&mut opened.session, excerpt);
            result.map_err(|error| error.localize(language))
        }
        OpenDocument::Pdf(_) => Err(language
            .pick(
                "в PDF вставляется только текст поля",
                "a PDF accepts only plain text in a field",
            )
            .to_owned()),
    }
}
