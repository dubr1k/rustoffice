//! По какому стандарту записывается новый файл.

use krilla::SerializeSettings;
use krilla::configure::{Archival, Configuration, ConfigurationBuilder, ValidationError};
use krilla::metadata::DateTime;
use ro_codecs::Moment;
use ro_i18n::Phrase;

use crate::PdfError;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Standard {
    #[default]
    Ordinary,
    /// PDF/A-2b: всё нужное для показа лежит в самом файле. Стандарт требует
    /// записать время создания.
    Archival { created: Moment },
}

const FAILED: Phrase = Phrase::new("запись PDF/A", "writing PDF/A");

impl Standard {
    pub(super) fn settings(self) -> Result<SerializeSettings, PdfError> {
        Ok(SerializeSettings {
            configuration: self.configuration()?,
            ..SerializeSettings::default()
        })
    }

    fn configuration(self) -> Result<Configuration, PdfError> {
        if self == Self::Ordinary {
            return Ok(Configuration::default());
        }
        let builder = ConfigurationBuilder::new().with_archival_validator(Archival::A2_B);
        builder.finish().map_err(|_| PdfError::Unsupported(FAILED))
    }

    pub(super) fn created(self) -> Option<DateTime> {
        let Self::Archival { created } = self else {
            return None;
        };
        let stamp = created.to_iso();
        let mut parts = stamp
            .split(|symbol: char| !symbol.is_ascii_digit())
            .map(|part| part.parse::<u16>().ok());
        let year = parts.next()??;
        let mut small = || u8::try_from(parts.next()??).ok();
        let (month, day) = (small()?, small()?);
        let (hour, minute, second) = (small()?, small()?, small()?);
        Some(
            DateTime::new(year)
                .month(month)
                .day(day)
                .hour(hour)
                .minute(minute)
                .second(second)
                .utc_offset_hour(0),
        )
    }
}

/// Что в документе мешает стандарту. Называется первая причина.
pub(super) fn obstacle(error: &ValidationError) -> Phrase {
    match error {
        ValidationError::ContainsNotDefGlyph(..) => Phrase::new(
            "PDF/A: в шрифте документа нет некоторых знаков текста",
            "PDF/A: a font of the document lacks some characters of the text",
        ),
        ValidationError::RestrictedLicense(..) => Phrase::new(
            "PDF/A: лицензия шрифта документа запрещает встраивание",
            "PDF/A: the license of a document font forbids embedding",
        ),
        ValidationError::TooManyIndirectObjects => Phrase::new(
            "PDF/A: документ слишком большой",
            "PDF/A: the document is too large",
        ),
        _ => Phrase::new(
            "PDF/A: содержимое страницы не подходит под стандарт",
            "PDF/A: the page content does not fit the standard",
        ),
    }
}
