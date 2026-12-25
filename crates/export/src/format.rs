use std::path::Path;

use ro_documents::{DocumentKind, Foreign};
use ro_i18n::Phrase;

/// Формат готового файла.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Format {
    Pdf,
    /// Копия PDF, в которой видимые пометки стали частью страницы.
    FlatPdf,
    /// PDF/A-2b для долгого хранения: шрифты и цвета лежат в самом файле.
    PdfA,
    /// По изображению на страницу.
    Png,
    /// По изображению JPEG на страницу PDF.
    Jpeg,
    /// Текст страниц PDF в UTF-8.
    Txt,
    /// Отдельный текстовый отчёт о видимых пометках PDF.
    Annotations,
    /// Одна веб-страница без внешних файлов.
    Html,
    Docx,
    Xlsx,
    /// Восстановление простой таблицы с числами по строкам PDF.
    XlsxTable,
    Pptx,
    /// Презентация с восстановлением редактируемых строк из PDF.
    PptxText,
    Rtf,
    Odt,
    Ods,
    Odp,
    /// Книга Excel в двоичном виде.
    Xlsb,
    /// Книга Excel 97–2003.
    Xls,
    /// Документ Word 97–2003.
    Doc,
    /// Презентация PowerPoint 97–2003.
    Ppt,
    /// Документы iWork: правки записываются в копию исходного файла.
    Pages,
    Numbers,
    Keynote,
    /// Значения листа. Каждый лист — отдельный файл.
    Csv,
    Tsv,
}

impl Format {
    pub const ALL: [Self; 26] = [
        Self::Pdf,
        Self::FlatPdf,
        Self::PdfA,
        Self::Png,
        Self::Jpeg,
        Self::Txt,
        Self::Annotations,
        Self::Html,
        Self::Docx,
        Self::Xlsx,
        Self::XlsxTable,
        Self::Pptx,
        Self::PptxText,
        Self::Rtf,
        Self::Odt,
        Self::Ods,
        Self::Odp,
        Self::Xlsb,
        Self::Xls,
        Self::Doc,
        Self::Ppt,
        Self::Pages,
        Self::Numbers,
        Self::Keynote,
        Self::Csv,
        Self::Tsv,
    ];

    /// Формат, который появляется только правкой такого же исходного файла.
    pub fn original(self) -> Option<Foreign> {
        match self {
            Self::Pages => Some(Foreign::Pages),
            Self::Numbers => Some(Foreign::Numbers),
            Self::Keynote => Some(Foreign::Keynote),
            _ => None,
        }
    }

    /// Форматы, доступные документу этого вида.
    pub fn of(kind: DocumentKind) -> &'static [Self] {
        match kind {
            DocumentKind::Markdown => &[Self::Pdf, Self::PdfA, Self::Png, Self::Html, Self::Docx],
            DocumentKind::Latex => &[
                Self::Pdf,
                Self::PdfA,
                Self::Png,
                Self::Html,
                Self::Docx,
                Self::Rtf,
                Self::Odt,
                Self::Doc,
            ],
            DocumentKind::Sheets => &[
                Self::Pdf,
                Self::PdfA,
                Self::Png,
                Self::Ods,
                Self::Xlsb,
                Self::Xls,
                Self::Numbers,
                Self::Csv,
                Self::Tsv,
            ],
            DocumentKind::Writer => &[
                Self::Pdf,
                Self::PdfA,
                Self::Png,
                Self::Html,
                Self::Rtf,
                Self::Odt,
                Self::Doc,
                Self::Pages,
            ],
            DocumentKind::Slides => &[
                Self::Pdf,
                Self::PdfA,
                Self::Png,
                Self::Odp,
                Self::Ppt,
                Self::Keynote,
            ],
            // Готовый PDF к стандарту не приводится: его шрифтов может не быть.
            DocumentKind::Pdf => &[
                Self::Pdf,
                Self::FlatPdf,
                Self::Png,
                Self::Jpeg,
                Self::Txt,
                Self::Annotations,
                Self::Docx,
                Self::Xlsx,
                Self::XlsxTable,
                Self::Pptx,
                Self::PptxText,
            ],
        }
    }

    /// Имя для машинных интерфейсов.
    pub fn id(self) -> &'static str {
        match self {
            Self::Pdf => "pdf",
            Self::FlatPdf => "flat_pdf",
            Self::PdfA => "pdfa",
            Self::Png => "png",
            Self::Jpeg => "jpeg",
            Self::Txt => "txt",
            Self::Annotations => "annotations",
            Self::Html => "html",
            Self::Docx => "docx",
            Self::Xlsx => "xlsx",
            Self::XlsxTable => "xlsx_table",
            Self::Pptx => "pptx",
            Self::PptxText => "pptx_text",
            Self::Rtf => "rtf",
            Self::Odt => "odt",
            Self::Ods => "ods",
            Self::Odp => "odp",
            Self::Xlsb => "xlsb",
            Self::Xls => "xls",
            Self::Doc => "doc",
            Self::Ppt => "ppt",
            Self::Pages => "pages",
            Self::Numbers => "numbers",
            Self::Keynote => "keynote",
            Self::Csv => "csv",
            Self::Tsv => "tsv",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        if id.eq_ignore_ascii_case("jpg") {
            return Some(Self::Jpeg);
        }
        let mut all = Self::ALL.into_iter();
        all.find(|format| format.id().eq_ignore_ascii_case(id))
    }

    /// Расширение файла без точки.
    pub fn extension(self) -> &'static str {
        match self {
            Self::PdfA | Self::FlatPdf => Self::Pdf.id(),
            Self::Jpeg => "jpg",
            Self::Annotations => Self::Txt.id(),
            Self::XlsxTable => Self::Xlsx.id(),
            Self::PptxText => Self::Pptx.id(),
            Self::Keynote => "key",
            other => other.id(),
        }
    }

    /// Обычный формат для файла с таким расширением.
    pub fn of_path(path: &Path) -> Option<Self> {
        Self::ALL.into_iter().find(|format| format.fits(path))
    }

    /// Подходит ли расширение файла к формату.
    pub fn fits(self, path: &Path) -> bool {
        let own = path.extension();
        own.is_some_and(|own| {
            own.eq_ignore_ascii_case(self.extension())
                || (self == Self::Jpeg && own.eq_ignore_ascii_case("jpeg"))
        })
    }

    pub fn name(self) -> Phrase {
        match self {
            Self::Pdf => Phrase::new("PDF", "PDF"),
            Self::FlatPdf => Phrase::new(
                "PDF со сведёнными пометками",
                "PDF with flattened annotations",
            ),
            Self::PdfA => Phrase::new("PDF/A для архива", "PDF/A for archiving"),
            Self::Png => Phrase::new("Изображения PNG", "PNG images"),
            Self::Jpeg => Phrase::new("Изображения JPEG", "JPEG images"),
            Self::Txt => Phrase::new("Текст PDF в UTF-8", "PDF text in UTF-8"),
            Self::Annotations => {
                Phrase::new("Отчёт о пометках PDF в TXT", "PDF annotation report in TXT")
            }
            Self::Html => Phrase::new("Веб-страница HTML", "HTML web page"),
            Self::Docx => Phrase::new("Документ Word", "Word document"),
            Self::Xlsx => Phrase::new("Книга Excel", "Excel workbook"),
            Self::XlsxTable => Phrase::new("Таблица Excel с числами", "Excel table with numbers"),
            Self::Pptx => Phrase::new("Презентация PowerPoint", "PowerPoint presentation"),
            Self::PptxText => Phrase::new(
                "PowerPoint с правкой текста",
                "PowerPoint with editable text",
            ),
            Self::Rtf => Phrase::new("Документ RTF", "RTF document"),
            Self::Odt => Phrase::new("Текст OpenDocument", "OpenDocument text"),
            Self::Ods => Phrase::new("Таблица OpenDocument", "OpenDocument spreadsheet"),
            Self::Odp => Phrase::new("Презентация OpenDocument", "OpenDocument presentation"),
            Self::Xlsb => Phrase::new("Двоичная книга Excel", "Excel binary workbook"),
            Self::Xls => Phrase::new("Книга Excel 97–2003", "Excel 97–2003 workbook"),
            Self::Doc => Phrase::new("Документ Word 97–2003", "Word 97–2003 document"),
            Self::Ppt => Phrase::new(
                "Презентация PowerPoint 97–2003",
                "PowerPoint 97–2003 presentation",
            ),
            Self::Pages => Phrase::new("Документ Pages", "Pages document"),
            Self::Numbers => Phrase::new("Таблица Numbers", "Numbers spreadsheet"),
            Self::Keynote => Phrase::new("Презентация Keynote", "Keynote presentation"),
            Self::Csv => Phrase::new("Таблица CSV", "CSV table"),
            Self::Tsv => Phrase::new("Таблица TSV", "TSV table"),
        }
    }

    /// Делится ли результат на страницы или листы, из которых можно выбрать.
    pub fn is_paged(self) -> bool {
        matches!(
            self,
            Self::Pdf
                | Self::FlatPdf
                | Self::PdfA
                | Self::Png
                | Self::Jpeg
                | Self::Txt
                | Self::Annotations
                | Self::Xlsx
                | Self::XlsxTable
                | Self::Pptx
                | Self::PptxText
                | Self::Csv
                | Self::Tsv
        )
    }
}
