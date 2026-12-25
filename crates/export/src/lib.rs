//! Экспорт открытых документов в другие форматы.
//!
//! Страницы рисует код окна, но самого окна не нужно: приложение, CLI и MCP
//! получают одинаковые файлы. Пакет ничего не записывает на диск и не меняет
//! документ.

mod beside;
mod booklet;
mod error;
mod footnotes;
mod format;
mod layout;
mod names;
mod numbering;
mod pages;
mod pdf_annotations;
mod pdf_office;
mod pdf_text;
mod picture;
mod process;
mod table;
mod tags;
mod transfer;
mod typeset;
mod web;
mod word;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use ro_documents::{DocumentKind, OpenDocument};
use ro_i18n::{Language, Phrase};
use ro_pdf_format::Standard;
use ro_tasks::Cancel;

pub use error::ExportError;
pub use format::Format;
pub use layout::Layout;
pub use names::paths;
pub use numbering::surround;
pub use pages::PageChoice;
pub use picture::encode_png;
pub use process::PdfProcess;
pub use ro_markdown_view::ReadPicture;
pub use ro_writer::ReviewView;
pub use typeset::{Allows, Origin, Papers, Remark, Typeset, typeset};

/// Точек на дюйм в изображениях, если не попросили другого.
pub const DEFAULT_DPI: u32 = 150;
/// Печатное качество. Дальше растёт только размер файла.
pub const MAX_DPI: u32 = 600;

/// Что экспортировать. Документ — независимая копия.
#[derive(Clone)]
pub struct Source {
    pub document: OpenDocument,
    /// Файл документа: по нему находятся рисунки Markdown.
    pub path: Option<PathBuf>,
    /// Как читать рисунки рядом с документом.
    pub read: ReadPicture,
    /// Название в свойствах файла.
    pub title: String,
    /// Файлы, из которых собирается документ LaTeX.
    pub papers: Papers,
}

impl Source {
    pub fn new(document: OpenDocument, path: Option<&Path>, read: ReadPicture) -> Self {
        let name = path.and_then(Path::file_stem).unwrap_or_default();
        Self {
            document,
            path: path.map(Path::to_owned),
            read,
            title: name.to_string_lossy().into_owned(),
            papers: Papers::default(),
        }
    }
}

/// Как экспортировать.
#[derive(Debug, Clone)]
pub struct Order {
    pub format: Format,
    /// Действие над выбранными листами в полной копии PDF.
    pub process: Option<PdfProcess>,
    /// Какие страницы нужны. По умолчанию все, а у презентации — все
    /// показываемые слайды.
    pub pages: Option<PageChoice>,
    pub dpi: u32,
    /// Раскладка презентации по листам.
    pub layout: Layout,
    /// Исправления Writer: с пометками, принятые или отклонённые.
    pub review: ReviewView,
    pub language: Language,
    /// Файл прочитает только принтер: пароль ему не нужен.
    pub is_printed: bool,
}

impl Order {
    pub fn new(format: Format, language: Language) -> Self {
        Self {
            format,
            process: None,
            pages: None,
            dpi: DEFAULT_DPI,
            layout: Layout::default(),
            review: ReviewView::Final,
            language,
            is_printed: false,
        }
    }
}

/// Один готовый файл.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exported {
    /// Номер страницы с единицы, если на каждую свой файл.
    pub page: Option<usize>,
    pub bytes: Vec<u8>,
}

/// Итог экспорта.
#[derive(Debug, Clone, Default)]
pub struct Outcome {
    pub files: Vec<Exported>,
    /// Размер документа с текущими правками перед сжатием сканов.
    pub before_compression: Option<usize>,
    /// Часть нарисованного не удалось передать точно.
    pub has_losses: bool,
    /// Чего в выбранном формате не бывает.
    pub notes: Vec<Phrase>,
    /// Замечания сборки LaTeX с местом в исходнике, на языке заказа.
    pub remarks: Vec<String>,
}

/// Ход работы: сколько страниц готово и сколько всего.
pub type Progress<'a> = &'a dyn Fn(usize, usize);

/// Готовит файлы. Источник после этого не нужен.
pub fn export(
    source: Source,
    order: &Order,
    cancel: &Cancel,
    progress: Progress<'_>,
) -> Result<Outcome, ExportError> {
    let kind = source.document.kind();
    if !Format::of(kind).contains(&order.format) {
        return Err(ExportError::Unsupported(kind, order.format));
    }
    if !(1..=MAX_DPI).contains(&order.dpi) {
        return Err(ExportError::Density);
    }
    if order.layout != Layout::Slides && kind != DocumentKind::Slides {
        return Err(ExportError::Layout(kind));
    }
    if let Some(action) = order.process {
        return process::run(source, order, cancel, progress, action);
    }
    // Выбор страниц DOCX доступен у PDF. У заметок Markdown страниц нет.
    if kind == DocumentKind::Pdf
        && matches!(
            order.format,
            Format::Docx | Format::Xlsx | Format::XlsxTable | Format::Pptx | Format::PptxText
        )
    {
        return pdf_office::convert(&source.document, order, cancel, progress);
    }
    if order.pages.is_some() && !order.format.is_paged() {
        return Err(ExportError::NoPages(order.format));
    }
    if let (OpenDocument::Pdf(opened), Format::Annotations) = (&source.document, order.format) {
        return pdf_annotations::report(
            &opened.file,
            opened.session.model(),
            order,
            cancel,
            progress,
        );
    }
    if let (OpenDocument::Pdf(opened), Format::Txt) = (&source.document, order.format) {
        return pdf_text::extract(opened.session.model(), order, cancel, progress);
    }
    if kind == DocumentKind::Latex {
        return typeset::files(source, order, cancel, progress);
    }
    if let (OpenDocument::Sheets(opened), Format::Csv | Format::Tsv) =
        (&source.document, order.format)
    {
        cancel.check()?;
        let delimiter = match order.format {
            Format::Tsv => '\t',
            _ => table::delimiter(order.language),
        };
        let model = opened.session.model();
        return table::files(model, delimiter, order.pages.as_ref(), order.language);
    }
    if let (OpenDocument::Sheets(opened), Format::Ods | Format::Xlsb | Format::Xls) =
        (&source.document, order.format)
    {
        cancel.check()?;
        let environment = opened.session.model().book.environment.clone();
        return transfer::workbook(&source, order.format, environment);
    }
    if let Some(original) = order.format.original() {
        if source.document.returns_to() != Some(original) {
            return Err(ExportError::NoOriginal(order.format));
        }
        cancel.check()?;
        let (bytes, notes) = source.document.write_back()?;
        return Ok(Outcome {
            files: vec![Exported { page: None, bytes }],
            notes,
            ..Outcome::default()
        });
    }
    if let (OpenDocument::Slides(_), Format::Odp | Format::Ppt) = (&source.document, order.format) {
        cancel.check()?;
        return transfer::slides(&source, order.format);
    }
    if let (OpenDocument::Writer(_), Format::Html | Format::Rtf | Format::Odt | Format::Doc) =
        (&source.document, order.format)
    {
        cancel.check()?;
        return transfer::text(&source, order);
    }
    if let (OpenDocument::Markdown(opened), false) = (&source.document, order.format.is_paged()) {
        cancel.check()?;
        let note = opened.session.model();
        let (bytes, has_losses) = match order.format {
            Format::Docx => word::document(&source, note, order.language, cancel)?,
            _ => {
                let (page, has_losses) = web::page(&source, note, order.language);
                (page.into_bytes(), has_losses)
            }
        };
        let files = vec![Exported { page: None, bytes }];
        return Ok(Outcome {
            files,
            has_losses,
            ..Outcome::default()
        });
    }
    let (bytes, numbers, has_losses) = match kind {
        DocumentKind::Pdf => {
            let (bytes, numbers) = booklet::pdf(&source.document, order)?;
            (bytes, numbers, false)
        }
        _ => {
            let pressed = booklet::press(source, order, cancel, progress)?;
            cancel.check()?;
            let standard = match order.format {
                Format::PdfA => Standard::Archival {
                    created: ro_documents::now(),
                },
                _ => Standard::Ordinary,
            };
            let bytes = ro_pdf_format::compose(&pressed.booklet, standard)?;
            (bytes, pressed.numbers, pressed.has_losses)
        }
    };
    let files = match order.format {
        Format::FlatPdf => {
            cancel.check()?;
            let (file, _) = ro_pdf_format::PdfFile::open(bytes, ro_codecs::Limits::default())?;
            let bytes = file.flattened()?;
            cancel.check()?;
            vec![Exported { page: None, bytes }]
        }
        Format::Pdf
        | Format::PdfA
        | Format::Txt
        | Format::Annotations
        | Format::Html
        | Format::Docx
        | Format::Xlsx
        | Format::XlsxTable
        | Format::Pptx
        | Format::PptxText
        | Format::Rtf
        | Format::Odt
        | Format::Ods
        | Format::Xlsb
        | Format::Xls
        | Format::Doc
        | Format::Ppt
        | Format::Pages
        | Format::Numbers
        | Format::Keynote
        | Format::Odp
        | Format::Csv
        | Format::Tsv => {
            vec![Exported { page: None, bytes }]
        }
        Format::Png | Format::Jpeg => {
            picture::pages(Arc::from(bytes), &numbers, order, cancel, progress)?
        }
    };
    Ok(Outcome {
        files,
        has_losses,
        ..Outcome::default()
    })
}

/// Адрес в сети или почта. По остальным ссылкам просмотрщик мог бы запустить
/// программу.
fn is_address(target: &str) -> bool {
    let known = ["http://", "https://", "mailto:", "tel:"];
    let own = target.trim().to_ascii_lowercase();
    known.iter().any(|scheme| own.starts_with(scheme))
}
