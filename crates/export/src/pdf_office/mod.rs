//! Локальное преобразование выбранных страниц PDF в новые документы Office.
//! Новые файлы строятся операциями редакторов. Их адаптеры при записи заново
//! открывают каждый пакет и сверяют его с моделью.

mod sheets;
mod slides;
mod writer;

use std::sync::Arc;

use ro_documents::{DocumentKind, OpenDocument, OpenOptions};
use ro_i18n::Phrase;
use ro_pdf::Page;
use ro_render_pdf::{Image, Renderer};
use ro_tasks::Cancel;

use crate::{ExportError, Exported, Format, Order, Outcome, Progress, booklet, picture};

struct Pages<'a> {
    source: &'a OpenDocument,
    pages: &'a [Page],
    numbers: Vec<usize>,
    order: &'a Order,
    cancel: &'a Cancel,
    progress: Progress<'a>,
}

impl Pages<'_> {
    fn page(&self, index: usize) -> Result<&Page, ExportError> {
        self.cancel.check()?;
        (self.progress)(index, self.numbers.len());
        self.cancel.check()?;
        Ok(&self.pages[self.numbers[index]])
    }

    fn renderer(&self) -> Result<Renderer, ExportError> {
        Ok(Renderer::open(self.bytes()?)?)
    }

    fn bytes(&self) -> Result<Arc<[u8]>, ExportError> {
        self.cancel.check()?;
        // Перезапись учитывает повороты, вставленные страницы и правки
        // содержимого. В картинки берём только видимую часть страницы.
        let (bytes, _) = booklet::pdf(self.source, self.order)?;
        Ok(Arc::from(bytes))
    }

    fn label(&self, index: usize) -> String {
        let page = self.order.language.pick("Страница", "Page");
        format!("{page} {}", self.numbers[index] + 1)
    }
}

/// Не накапливаем в новом документе больше изображений, чем сможем открыть.
struct Pictures {
    remaining: u64,
}

impl Pictures {
    fn new() -> Self {
        Self {
            remaining: ro_codecs::Limits::default().max_file_bytes,
        }
    }

    fn png(&mut self, image: &Image) -> Result<Arc<[u8]>, ExportError> {
        let bytes = picture::png(image)?;
        self.remaining = self.remaining.checked_sub(bytes.len() as u64).ok_or(
            ExportError::PdfText(Phrase::new(
                "Слишком много изображений для одного файла. Выберите меньше страниц или уменьшите разрешение",
                "The images are too large for one file. Select fewer pages or lower the resolution",
            )))?;
        Ok(bytes.into())
    }
}

pub(super) fn convert(
    source: &OpenDocument,
    order: &Order,
    cancel: &Cancel,
    progress: Progress<'_>,
) -> Result<Outcome, ExportError> {
    cancel.check()?;
    let unsupported = || ExportError::Unsupported(source.kind(), order.format);
    let OpenDocument::Pdf(opened) = source else {
        return Err(unsupported());
    };
    let pages = &opened.session.model().pages;
    let numbers = booklet::chosen(order.pages.as_ref(), pages.len())?;
    if numbers.is_empty() {
        return Err(ExportError::Empty);
    }
    // До применения отметок исходный текст и пиксели ещё доступны в модели.
    for &number in &numbers {
        let page = &pages[number];
        if page.may_hide_data(&page.bounds()) {
            return Err(ExportError::PdfText(Phrase::new(
                "На выбранных страницах есть отметки удаления или неизвестные пометки. Проверьте их и экспортируйте очищенную копию",
                "Selected pages contain pending redactions or unknown annotations. Check them and export the redacted copy",
            )));
        }
    }
    let input = Pages {
        source,
        pages,
        numbers,
        order,
        cancel,
        progress,
    };
    let kind = match order.format {
        Format::Docx => DocumentKind::Writer,
        Format::Xlsx | Format::XlsxTable => DocumentKind::Sheets,
        Format::Pptx | Format::PptxText => DocumentKind::Slides,
        _ => return Err(unsupported()),
    };
    let mut options = OpenOptions::default();
    options.environment.language = order.language;
    let mut output = OpenDocument::blank(kind, &options)?;
    let notes = match &mut output {
        OpenDocument::Writer(doc) => writer::build(&input, &mut doc.session)?,
        OpenDocument::Sheets(doc) => sheets::build(&input, &mut doc.session)?,
        OpenDocument::Slides(doc) => slides::build(&input, &mut doc.session)?,
        _ => return Err(unsupported()),
    };
    cancel.check()?;
    let bytes = output.write()?;
    cancel.check()?;
    Ok(Outcome {
        files: vec![Exported { page: None, bytes }],
        notes,
        ..Outcome::default()
    })
}
