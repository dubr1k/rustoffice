//! Разновидность файла Office: документ, шаблон или показ, с макросами и без.
//!
//! Office сверяет расширение с типом главной части и не открывает файл, если
//! они расходятся. Поэтому копия шаблона с расширением документа получает тип
//! документа. Макросы при этом не добавляются и не удаляются: файл с ними
//! остаётся файлом с макросами.

use ro_codecs::Limits;
use ro_opc::Package;

use crate::{DocumentError, OpenDocument};

/// Книга с макросами.
pub(crate) const BOOK_WITH_MACROS: &str = "application/vnd.ms-excel.sheet.macroEnabled.main+xml";

/// Расширение и тип главной части. Первая пара каждой строки — документ.
const FAMILIES: [&[(&str, &str)]; 6] = [
    &[
        (
            "docx",
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml",
        ),
        (
            "dotx",
            "application/vnd.openxmlformats-officedocument.wordprocessingml.template.main+xml",
        ),
    ],
    &[
        (
            "docm",
            "application/vnd.ms-word.document.macroEnabled.main+xml",
        ),
        (
            "dotm",
            "application/vnd.ms-word.template.macroEnabledTemplate.main+xml",
        ),
    ],
    &[
        (
            "xlsx",
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml",
        ),
        (
            "xltx",
            "application/vnd.openxmlformats-officedocument.spreadsheetml.template.main+xml",
        ),
    ],
    &[
        ("xlsm", BOOK_WITH_MACROS),
        (
            "xltm",
            "application/vnd.ms-excel.template.macroEnabled.main+xml",
        ),
    ],
    &[
        (
            "pptx",
            "application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml",
        ),
        (
            "potx",
            "application/vnd.openxmlformats-officedocument.presentationml.template.main+xml",
        ),
        (
            "ppsx",
            "application/vnd.openxmlformats-officedocument.presentationml.slideshow.main+xml",
        ),
    ],
    &[
        (
            "pptm",
            "application/vnd.ms-powerpoint.presentation.macroEnabled.main+xml",
        ),
        (
            "potm",
            "application/vnd.ms-powerpoint.template.macroEnabled.main+xml",
        ),
        (
            "ppsm",
            "application/vnd.ms-powerpoint.slideshow.macroEnabled.main+xml",
        ),
    ],
];

fn family(kind: &str) -> Option<&'static [(&'static str, &'static str)]> {
    let mut families = FAMILIES.into_iter();
    families.find(|family| family.iter().any(|(_, own)| own.eq_ignore_ascii_case(kind)))
}

/// Тип главной части для расширения. `None` — менять нечего.
fn wanted(kind: &str, extension: &str) -> Option<&'static str> {
    let mut family = family(kind)?.iter();
    let (_, own) = family.find(|(known, _)| known.eq_ignore_ascii_case(extension))?;
    (!own.eq_ignore_ascii_case(kind)).then_some(*own)
}

fn main_type(package: &Package) -> Result<(String, String), DocumentError> {
    let main = package.main_part()?;
    let kind = package.content_type(&main)?.unwrap_or_default();
    Ok((main, kind))
}

impl OpenDocument {
    fn package(&self) -> Option<&Package> {
        match self {
            Self::Writer(opened) => Some(opened.file.package()),
            Self::Sheets(opened) => Some(opened.file.package()),
            Self::Slides(opened) => Some(opened.file.package()),
            Self::Markdown(_) | Self::Latex(_) | Self::Pdf(_) => None,
        }
    }

    /// Тип главной части, с которым документ запишется: появившиеся макросы
    /// его меняют.
    fn wanted_type(&self) -> Option<String> {
        let package = self.package()?;
        let (main, kind) = main_type(package).ok()?;
        let had_macros = package.related(&main, "vbaProject").ok()?.is_some();
        let has_macros = self.macros().is_some();
        let own = (has_macros != had_macros).then(|| ro_vba::kind_for(&kind, has_macros));
        Some(own.flatten().map_or(kind, str::to_owned))
    }

    /// Откроет ли Office этот документ под таким расширением. Файл с макросами
    /// и файл без них он различает по расширению и чужое не открывает.
    pub fn fits(&self, extension: &str) -> bool {
        let Some(own) = self.wanted_type().and_then(|kind| family(&kind)) else {
            return true;
        };
        let is = |all: &[(&str, &str)]| {
            all.iter()
                .any(|(known, _)| known.eq_ignore_ascii_case(extension))
        };
        is(own) || !FAMILIES.into_iter().any(is)
    }

    pub(crate) fn limits(&self) -> Limits {
        let package = self.package();
        package.map_or_else(Limits::default, |package| *package.limits())
    }

    /// Расширение обычного документа для этого файла: `docx` для `dotx`,
    /// `docm` для `dotm`.
    pub fn plain_extension(&self) -> &'static str {
        let family = self.wanted_type().and_then(|kind| family(&kind));
        family.map_or(self.kind().extension(), |family| family[0].0)
    }

    /// Собирает файл для записи под именем с этим расширением. Документ с
    /// паролем шифруется.
    pub fn write_as(&self, extension: &str) -> Result<Vec<u8>, DocumentError> {
        if !self.fits(extension) {
            return Err(DocumentError::Extension(self.plain_extension()));
        }
        let bytes = self.write()?;
        let Some(package) = self.package() else {
            return Ok(bytes);
        };
        let kind = self.wanted_type().unwrap_or_default();
        let bytes = match wanted(&kind, extension) {
            Some(kind) => retype(bytes, kind, *package.limits())?,
            None => bytes,
        };
        self.sealed(bytes)
    }
}

fn retype(bytes: Vec<u8>, kind: &str, limits: Limits) -> Result<Vec<u8>, DocumentError> {
    let mut package = Package::open(bytes, limits)?;
    let main = package.main_part()?;
    package.set_content_type(&main, kind)?;
    let bytes = package.to_bytes()?;
    let (_, actual) = main_type(&Package::open(bytes.clone(), limits)?)?;
    if actual != kind {
        return Err(DocumentError::Verification {
            russian: "тип файла не изменился".into(),
            english: "the file type did not change".into(),
        });
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DocumentKind, OpenOptions};

    #[test]
    fn template_becomes_a_document_and_back() {
        let options = OpenOptions::default();
        for (kind, template) in [
            (DocumentKind::Writer, "dotx"),
            (DocumentKind::Sheets, "xltx"),
            (DocumentKind::Slides, "potx"),
        ] {
            let blank = OpenDocument::blank(kind, &options).unwrap();
            let bytes = blank.write_as(template).unwrap();
            let opened = OpenDocument::open(bytes, &options).unwrap();
            assert_eq!(opened.plain_extension(), kind.extension());
            let (_, before) = main_type(opened.package().unwrap()).unwrap();
            assert!(before.contains("template"), "{before}");
            let bytes = opened.write_as(kind.extension()).unwrap();
            let opened = OpenDocument::open(bytes, &options).unwrap();
            let (_, after) = main_type(opened.package().unwrap()).unwrap();
            assert!(!after.contains("template"), "{after}");
        }
    }

    #[test]
    fn macros_are_neither_added_nor_dropped() {
        let word = FAMILIES[0][0].1;
        assert_eq!(wanted(word, "docm"), None);
        assert_eq!(wanted(word, "docx"), None);
        assert_eq!(wanted(FAMILIES[1][1].1, "docm"), Some(FAMILIES[1][0].1));
        assert_eq!(wanted(FAMILIES[1][1].1, "docx"), None);
    }
}
