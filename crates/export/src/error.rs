use ro_documents::{DocumentError, DocumentKind};
use ro_i18n::{Language, Localize, localized_error, tr};
use ro_paper_view::PressError;
use ro_pdf_format::PdfError;
use ro_render_pdf::RenderError;
use ro_tasks::Cancelled;

use crate::{Format, MAX_DPI};

/// Почему файл не готов.
#[derive(Debug)]
pub enum ExportError {
    /// Документ этого вида в такой формат не записывается.
    Unsupported(DocumentKind, Format),
    /// Файл такого формата получается только из такого же исходного файла.
    NoOriginal(Format),
    /// В документе нечего показать.
    Empty,
    /// В выбранных страницах нет доступного для экспорта текста.
    PdfText(ro_i18n::Phrase),
    Processing(ro_i18n::Phrase),
    /// Выбор страниц записан с ошибкой.
    Pages(String),
    /// В этом формате нет страниц, выбирать не из чего.
    NoPages(Format),
    /// Раздаточные материалы бывают только у презентации.
    Layout(DocumentKind),
    /// Страницы с таким номером нет, рядом их число.
    UnknownPage(usize, usize),
    TooManyPages(usize),
    Density,
    Cancelled,
    /// Страница не нарисована.
    Press(PressError),
    /// Файл не собран или не прочитан обратно.
    Pdf(PdfError),
    Document(DocumentError),
    Edit(ro_pdf::EditError),
    Writer(ro_writer::EditError),
    Sheets(ro_sheets::EditError),
    Slides(ro_slides::EditError),
    Render(RenderError),
    Picture,
    /// Таблица в тексте не собрана.
    Table(ro_delimited::DelimitedError),
    Rtf(ro_rtf::RtfError),
    OpenDocument(ro_odf::OdfError),
    Page(ro_html::PageError),
    /// Главный файл проекта LaTeX не прочитан.
    Papers(ro_latex::Absent),
    /// Записанный документ не прочитан для переноса.
    Package(ro_opc::OpcError),
    /// То же для книги.
    Workbook(ro_xlsx::XlsxError),
    /// Двоичная книга не записана.
    Binary(ro_xlsb::XlsbError),
    /// Книга Excel 97–2003 не записана.
    Xls(ro_xls::XlsError),
    /// Документ Word 97–2003 не записан.
    Doc(ro_doc::DocError),
    /// Презентация PowerPoint 97–2003 не записана.
    Ppt(ro_ppt::PptError),
    /// То же для презентации.
    Presentation(ro_pptx::PptxError),
}

impl Localize for ExportError {
    fn localize(&self, language: Language) -> String {
        match self {
            Self::Unsupported(kind, format) => {
                let (kind, format) = (kind.name().get(language), format.name().get(language));
                tr!(
                    language,
                    "экспорт недоступен: {kind} → {format}",
                    "export is not available: {kind} → {format}"
                )
            }
            Self::NoOriginal(format) => {
                let format = format.name().get(language);
                tr!(
                    language,
                    "{format}: с нуля такой файл не создаётся, правки записываются в копию файла того же формата",
                    "{format}: such a file is not created from scratch, edits are written to a copy of a file of the same format"
                )
            }
            Self::Empty => tr!(
                language,
                "в документе нет страниц для экспорта",
                "the document has no pages to export"
            ),
            Self::PdfText(reason) | Self::Processing(reason) => reason.get(language).to_owned(),
            Self::Pages(text) => tr!(
                language,
                "страницы записаны неверно: «{text}». Пример: 1-3, 5",
                "the page list is wrong: \"{text}\". Example: 1-3, 5"
            ),
            Self::NoPages(format) => {
                let format = format.name().get(language);
                tr!(
                    language,
                    "{format}: деления на страницы нет, уберите выбор страниц",
                    "{format}: there are no pages, remove the page list"
                )
            }
            Self::Layout(kind) => {
                let kind = kind.name().get(language);
                tr!(
                    language,
                    "раскладка по листам есть только у презентации, а это {kind}",
                    "only a presentation has a page layout, this is {kind}"
                )
            }
            Self::UnknownPage(page, count) => tr!(
                language,
                "страницы {page} нет, всего страниц: {count}",
                "there is no page {page}, the document has {count}"
            ),
            Self::TooManyPages(count) => tr!(
                language,
                "слишком много страниц: {count}. Выберите часть",
                "too many pages: {count}. Choose some of them"
            ),
            Self::Density => tr!(
                language,
                "плотность изображения должна быть от 1 до {MAX_DPI} точек на дюйм",
                "the image density must be from 1 to {MAX_DPI} dots per inch"
            ),
            Self::Cancelled => tr!(language, "экспорт остановлен", "the export was stopped"),
            Self::Press(error) => error.localize(language),
            Self::Pdf(error) => error.localize(language),
            Self::Document(error) => error.localize(language),
            Self::Edit(error) => error.localize(language),
            Self::Writer(error) => error.localize(language),
            Self::Sheets(error) => error.localize(language),
            Self::Slides(error) => error.localize(language),
            Self::Render(error) => error.localize(language),
            Self::Table(error) => error.localize(language),
            Self::Rtf(error) => error.localize(language),
            Self::OpenDocument(error) => error.localize(language),
            Self::Page(error) => error.localize(language),
            Self::Package(error) => error.localize(language),
            Self::Workbook(error) => error.localize(language),
            Self::Binary(error) => error.localize(language),
            Self::Xls(error) => error.localize(language),
            Self::Doc(error) => error.localize(language),
            Self::Ppt(error) => error.localize(language),
            Self::Presentation(error) => error.localize(language),
            Self::Papers(_) => tr!(
                language,
                "главный файл проекта LaTeX не прочитан",
                "the main file of the LaTeX project was not read"
            ),
            Self::Picture => tr!(
                language,
                "изображение страницы не записано",
                "the page image was not written"
            ),
        }
    }
}

localized_error!(ExportError);

macro_rules! from_error {
    ($($error:ident => $variant:ident),*) => {$(
        impl From<$error> for ExportError {
            fn from(error: $error) -> Self {
                Self::$variant(error)
            }
        }
    )*};
}

from_error!(PressError => Press, PdfError => Pdf, DocumentError => Document, RenderError => Render);

impl From<Cancelled> for ExportError {
    fn from(_: Cancelled) -> Self {
        Self::Cancelled
    }
}
