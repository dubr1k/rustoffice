//! Страницы документа из кода окна.

mod handout;
mod markdown;
mod sheets;
mod slides;
mod writer;

pub(crate) use writer::ROUGH;

use std::sync::Arc;

use egui::Rect;
use ro_documents::{OpenDocument, OpenOptions};
use ro_paper::{Area, Booklet, Heading, Leaf, Link, Target};
use ro_paper_view::Press;
use ro_tasks::Cancel;
use ro_view_kit::Kit;

use crate::{ExportError, Format, Order, PageChoice, Progress, Source};

/// Больше страниц за один раз не бывает нужно: такой лист чаще всего
/// оформлен до последней строки по ошибке.
const MAX_PAGES: usize = 20_000;

/// Готовые страницы и их номера в документе с нуля.
pub(crate) struct Pressed {
    pub booklet: Booklet,
    pub numbers: Vec<usize>,
    pub has_losses: bool,
}

/// Общее для всех видов: станок, шрифты и сообщения о ходе.
struct Shop<'a> {
    press: Press,
    kit: Kit,
    title: String,
    order: &'a Order,
    cancel: &'a Cancel,
    progress: Progress<'a>,
}

/// Собранное из документа: страницы и оглавление по номерам этих страниц.
#[derive(Default)]
struct Sewn {
    leaves: Vec<Leaf>,
    outline: Vec<Heading>,
    numbers: Vec<usize>,
}

impl Shop<'_> {
    /// Номера страниц, которые нужны.
    fn chosen(&self, count: usize) -> Result<Vec<usize>, ExportError> {
        let chosen = chosen(self.order.pages.as_ref(), count)?;
        match chosen.len() {
            0 => Err(ExportError::Empty),
            count if count > MAX_PAGES => Err(ExportError::TooManyPages(count)),
            _ => Ok(chosen),
        }
    }

    /// Отмечает начало страницы. Остановка возможна только здесь.
    fn step(&self, done: usize, total: usize) -> Result<(), ExportError> {
        self.cancel.check()?;
        (self.progress)(done, total);
        Ok(())
    }
}

pub(super) fn chosen(pages: Option<&PageChoice>, count: usize) -> Result<Vec<usize>, ExportError> {
    match pages {
        Some(pages) => pages.of(count),
        None => Ok((0..count).collect()),
    }
}

pub(crate) fn press(
    source: Source,
    order: &Order,
    cancel: &Cancel,
    progress: Progress<'_>,
) -> Result<Pressed, ExportError> {
    let mut shop = Shop {
        press: Press::new(),
        kit: Kit::new(order.language),
        title: source.title.clone(),
        order,
        cancel,
        progress,
    };
    let title = source.title.clone();
    let mut sewn = match &source.document {
        OpenDocument::Writer(_) => writer::sew(&mut shop, source)?,
        OpenDocument::Sheets(_) => sheets::sew(&mut shop, source)?,
        OpenDocument::Slides(_) => slides::sew(&mut shop, source)?,
        OpenDocument::Markdown(_) => markdown::sew(&mut shop, source)?,
        OpenDocument::Latex(_) | OpenDocument::Pdf(_) => Sewn::default(),
    };
    for heading in &mut sewn.outline {
        // Уровни в файле считаются с нуля и не пропускаются.
        heading.text = heading.text.trim().to_owned();
    }
    sewn.outline.retain(|heading| !heading.text.is_empty());
    Ok(Pressed {
        has_losses: shop.press.has_losses(),
        numbers: sewn.numbers,
        booklet: Booklet {
            title: Some(title).filter(|title| !title.is_empty()),
            author: None,
            language: Some(order.language.tag().to_owned()),
            leaves: sewn.leaves,
            outline: sewn.outline,
        },
    })
}

/// PDF остаётся собой: записываются его правки и выбранные страницы.
pub(crate) fn pdf(
    document: &OpenDocument,
    order: &Order,
) -> Result<(Vec<u8>, Vec<usize>), ExportError> {
    // Точкам и бумаге пароль не нужен. Файл PDF остаётся защищённым.
    let is_open = order.is_printed
        || matches!(
            order.format,
            Format::Png | Format::Jpeg | Format::Docx | Format::Pptx | Format::PptxText
        );
    let mut document = match document {
        OpenDocument::Pdf(opened) if is_open && opened.file.is_locked() => {
            let bytes = Arc::clone(opened.file.bytes());
            OpenDocument::open(bytes, &OpenOptions::default())?
        }
        other => other.clone(),
    };
    let mut numbers = Vec::new();
    if let OpenDocument::Pdf(opened) = &mut document {
        let count = opened.session.model().pages.len();
        numbers = chosen(order.pages.as_ref(), count)?;
        if numbers.is_empty() {
            return Err(ExportError::Empty);
        }
        if numbers.len() < count {
            let edit = opened.session.model().keep_pages(&numbers);
            let done = edit.and_then(|edit| opened.session.commit(edit));
            done.map_err(ExportError::Edit)?;
        }
    }
    Ok((document.write()?, numbers))
}

fn area(rect: Rect) -> Area {
    Area {
        left: rect.left(),
        top: rect.top(),
        right: rect.right(),
        bottom: rect.bottom(),
    }
}

/// Ссылка на адрес в сети или почту. Остальные в файл не попадают: просмотрщик
/// мог бы запустить по ним программу.
fn address(rect: Rect, address: &str) -> Option<Link> {
    let area = area(rect);
    (crate::is_address(address) && !area.is_empty()).then(|| Link {
        area,
        target: Target::Address(address.trim().to_owned()),
    })
}
