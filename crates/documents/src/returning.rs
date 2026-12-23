//! Запись правок обратно в копию файла, из которого прочитан документ. Так
//! сохраняются документы iWork: создать их с нуля программа не умеет.

use std::sync::Arc;

use ro_calc::Environment;
use ro_codecs::Limits;
use ro_i18n::Phrase;
use ro_iwork::{IworkError, Original};
use ro_manuscript::Manuscript;
use ro_opc::Package;

use crate::{DocumentError, Foreign, OpenDocument, OpenOptions, iwork};

type Returned = (Vec<u8>, Vec<Phrase>);

/// Текст так, как он запишется в DOCX.
fn manuscript(document: &OpenDocument) -> Result<Manuscript, DocumentError> {
    let package = Package::open(document.write()?, Limits::default())?;
    Ok(ro_manuscript_docx::read(&package)?.0)
}

impl OpenDocument {
    /// Формат исходного файла, в копию которого можно записать правки.
    pub fn returns_to(&self) -> Option<Foreign> {
        let origin = self.origin()?;
        origin.source.is_some().then_some(origin.format)
    }

    /// Копия исходного файла с правками и то, что в ней осталось прежним.
    /// Готовый файл перечитан и сверен с правками.
    pub fn write_back(&self) -> Result<Returned, DocumentError> {
        let source = self.origin().and_then(|own| own.source.clone());
        let Some(source) = source else {
            return Err(DocumentError::Unsupported(Phrase::new(
                "запись в этот формат: документ открыт не из него",
                "writing to this format: the document was not opened from it",
            )));
        };
        let limits = Limits::default();
        let environment = match self {
            Self::Sheets(opened) => opened.session.model().book.environment.clone(),
            _ => Environment::default(),
        };
        let language = environment.language;
        let options = OpenOptions {
            limits,
            environment: environment.clone(),
            ..OpenOptions::default()
        };
        let failed = |error: IworkError| DocumentError::verification(&error);
        let file = Original::open(Arc::clone(&source), limits, language).map_err(failed)?;
        let before = iwork::read(&source, &options)?;
        let written = match (&before, self) {
            (Self::Writer(_), Self::Writer(_)) => {
                file.write_text(manuscript(&before)?, &manuscript(self)?)
            }
            (Self::Sheets(_), Self::Sheets(_)) => {
                let ledger = |own: &Self| -> Result<_, DocumentError> {
                    let bytes = own.write()?;
                    Ok(ro_ledger::read(bytes, &limits, environment.clone())?)
                };
                file.write_book(&ledger(&before)?, &ledger(self)?)
            }
            (Self::Slides(before), Self::Slides(after)) => {
                file.write_deck(before.session.model(), after.session.model())
            }
            _ => Err(IworkError::Damaged),
        };
        written.map_err(failed)
    }
}
