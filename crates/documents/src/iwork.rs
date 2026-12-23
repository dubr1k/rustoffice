//! Документы Pages, Numbers и Keynote.

use std::sync::Arc;

use ro_iwork::{Content, Family};

use crate::{DocumentError, Foreign, OpenDocument, OpenOptions, foreign};

/// Читает документ в свой редактор. Какая программа его создала, видно только
/// внутри файла.
pub(crate) fn read(bytes: &[u8], options: &OpenOptions) -> Result<OpenDocument, DocumentError> {
    let language = options.environment.language;
    let read = ro_iwork::read(Arc::from(bytes), options.limits, language);
    let read = read.map_err(|error| DocumentError::of(&error))?;
    let format = match read.family {
        Family::Pages => Foreign::Pages,
        Family::Numbers => Foreign::Numbers,
        Family::Keynote => Foreign::Keynote,
    };
    let mut document = match read.content {
        Content::Text(own) => foreign::text(format, (*own, read.notices), None, options),
        Content::Book(own) => foreign::workbook(format, (*own, read.notices), None, options),
        Content::Deck(own) => foreign::slides(format, (*own, read.notices), None, options),
        // В снимок страниц правки не вернуть.
        Content::Pages(own) => {
            return foreign::converted(format, (own, read.notices), options);
        }
    }?;
    if !read.is_preview {
        document.set_source(Arc::from(bytes));
    }
    Ok(document)
}
