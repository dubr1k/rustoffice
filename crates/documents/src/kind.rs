//! Вид документа определяется по содержимому, а не по расширению.

mod pdf;

use ro_codecs::Limits;
use ro_i18n::Phrase;
use ro_opc::{Family, OpcError, Package};

use crate::{DocumentError, Foreign};

const ADDIN: &str = "application/vnd.ms-excel.addin.macroEnabled.main+xml";

/// Где искать класс документа LaTeX.
const PROBE: usize = 16 * 1024;

type Detected = (DocumentKind, Option<Foreign>);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DocumentKind {
    Writer,
    Sheets,
    Slides,
    Markdown,
    /// Исходник LaTeX: документ, стиль или список литературы.
    Latex,
    Pdf,
}

impl DocumentKind {
    pub const ALL: [Self; 6] = [
        Self::Writer,
        Self::Sheets,
        Self::Slides,
        Self::Markdown,
        Self::Latex,
        Self::Pdf,
    ];

    /// Постоянное имя для машинных интерфейсов.
    pub fn id(self) -> &'static str {
        match self {
            Self::Writer => "writer",
            Self::Sheets => "sheets",
            Self::Slides => "slides",
            Self::Markdown => "markdown",
            Self::Latex => "latex",
            Self::Pdf => "pdf",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.id() == id)
    }

    pub fn name(self) -> Phrase {
        match self {
            Self::Writer => Phrase::new("Документ", "Document"),
            Self::Sheets => Phrase::new("Таблица", "Spreadsheet"),
            Self::Slides => Phrase::new("Презентация", "Presentation"),
            Self::Markdown => Phrase::new("Markdown", "Markdown"),
            Self::Latex => Phrase::new("LaTeX", "LaTeX"),
            Self::Pdf => Phrase::new("PDF", "PDF"),
        }
    }

    /// Расширение новых файлов.
    pub fn extension(self) -> &'static str {
        match self {
            Self::Writer => "docx",
            Self::Sheets => "xlsx",
            Self::Slides => "pptx",
            Self::Markdown => "md",
            Self::Latex => "tex",
            Self::Pdf => "pdf",
        }
    }

    /// Расширения, которые показывает диалог открытия.
    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            Self::Writer => &["docx", "docm", "dotx", "dotm"],
            Self::Sheets => &["xlsx", "xlsm", "xltx", "xltm"],
            Self::Slides => &["pptx", "pptm", "potx", "potm", "ppsx", "ppsm"],
            Self::Markdown => ro_source::CodeLanguage::EXTENSIONS,
            Self::Latex => &["tex", "ltx", "bib", "sty", "cls"],
            Self::Pdf => &["pdf"],
        }
    }

    /// Всё, что редактор умеет открыть, вместе с чужими форматами.
    pub fn readable(self) -> Vec<&'static str> {
        let foreign = crate::Foreign::ALL.into_iter();
        let foreign = foreign.filter(|format| format.kind() == self);
        let own = self.extensions().iter();
        own.chain(foreign.flat_map(crate::Foreign::extensions))
            .copied()
            .collect()
    }

    /// Вид документа и формат, если пакет OOXML сначала надо перевести в
    /// обычный.
    pub(crate) fn detect(bytes: &[u8], limits: Limits) -> Result<Detected, DocumentError> {
        // Сначала распознаём внешний формат. В шаблонах iWork сразу
        // за первым заголовком ZIP может лежать несжатая страница PDF.
        if bytes.starts_with(b"{\\rtf") {
            let what = Phrase::new("формат RTF", "RTF files");
            return Err(DocumentError::Unsupported(what));
        }
        // У записей ZIP после PK идёт двоичный код. Сами две буквы
        // встречаются и в обычном тексте. Усечённую запись проверит архиватор.
        if let [b'P', b'K', code, ..] = bytes
            && code.is_ascii_control()
            && !code.is_ascii_whitespace()
        {
            return Self::of_package(bytes, limits);
        }
        if pdf::has_header(bytes) {
            return Ok((Self::Pdf, None));
        }
        // Остальное — текст. Документ LaTeX называет свой класс в самом начале,
        // части проекта видны только по расширению.
        let is_latex = ro_latex::is_document(&bytes[..bytes.len().min(PROBE)]);
        let kind = if is_latex {
            Self::Latex
        } else {
            Self::Markdown
        };
        Ok((kind, None))
    }

    fn of_package(bytes: &[u8], limits: Limits) -> Result<Detected, DocumentError> {
        const ARCHIVE: Phrase =
            Phrase::new("содержимое этого архива", "the contents of this archive");
        let package = match Package::open(bytes, limits) {
            Ok(package) => package,
            // Чей это документ, скажет его чтение.
            Err(OpcError::Foreign(Family::IWork)) => {
                return Ok((Self::Writer, Some(Foreign::Pages)));
            }
            Err(OpcError::Foreign(Family::OpenDocument)) => {
                let what = Phrase::new("форматы OpenDocument", "OpenDocument files");
                return Err(DocumentError::Unsupported(what));
            }
            Err(OpcError::Foreign(Family::Unknown)) => {
                return Err(DocumentError::Unsupported(ARCHIVE));
            }
            Err(other) => return Err(DocumentError::of(&other)),
        };
        let content = package
            .main_part()
            .and_then(|main| package.content_type(&main))
            .map_err(|error| DocumentError::of(&error))?
            .unwrap_or_default();
        if ro_xlsb::is_xlsb(&package)? {
            return Ok((Self::Sheets, Some(Foreign::Xlsb)));
        }
        if content.eq_ignore_ascii_case(ADDIN) {
            return Ok((Self::Sheets, Some(Foreign::Xlam)));
        }
        let is_strict = ro_strict::is_strict(&package)?;
        [
            ("word", Self::Writer),
            ("spreadsheetml", Self::Sheets),
            ("ms-excel", Self::Sheets),
            ("presentationml", Self::Slides),
            ("ms-powerpoint", Self::Slides),
        ]
        .into_iter()
        .find(|(mark, _)| content.contains(mark))
        .map(|(_, kind)| (kind, is_strict.then_some(Foreign::Strict(kind))))
        .ok_or(DocumentError::Unsupported(ARCHIVE))
    }
}
