//! Изменение выбранных листов в новой копии документа.
//! До успешной проверки всех страниц результат не выдаётся.

mod book;
mod perspective;
mod scan;
mod skew;

use ro_codecs::Limits;
use ro_documents::OpenDocument;
use ro_i18n::Phrase;
use ro_pdf::{Document, Page, Rect};
use ro_pdf_format::{PageFrame, PdfFile};
use ro_tasks::Cancel;
use std::str::FromStr;

use crate::{ExportError, Exported, Format, Order, Outcome, Progress, Source, booklet};

const MM: f32 = 72. / 25.4;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PdfProcess {
    /// Отступы слева, сверху, справа и снизу в миллиметрах.
    Crop([f32; 4]),
    Size([f32; 2]),
    /// Положение разделителя в процентах ширины.
    Split(f32),
    Color,
    Mono,
    Deskew,
    /// Проценты по X и Y. Углы от верхнего левого по часовой стрелке.
    Perspective([f32; 8]),
    /// Сторона корешка и изгиб исходных строк в процентах высоты, вниз со знаком плюс.
    Book {
        right: bool,
        bend: f32,
    },
    Clean([f32; 4]),
    Compress(u8),
}

fn invalid() -> ExportError {
    ExportError::Processing(Phrase::new(
        "Проверьте параметры обработки PDF, размеры листа и отступы в миллиметрах",
        "Check PDF processing options, page size and margins in millimetres",
    ))
}

impl FromStr for PdfProcess {
    type Err = ExportError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        fn dimensions<const N: usize>(s: &str) -> Result<[f32; N], ExportError> {
            let mut values = s.split(',');
            let mut output = [0.; N];
            for v in &mut output {
                *v = values
                    .next()
                    .ok_or_else(invalid)?
                    .trim()
                    .parse()
                    .map_err(|_| invalid())?;
            }
            if values.next().is_some() {
                return Err(invalid());
            }
            Ok(output)
        }
        let action = match text.split_once(':') {
            Some(("crop", args)) => Self::Crop(dimensions(args)?),
            Some(("size", args)) => Self::Size(dimensions(args)?),
            Some(("split", args)) => Self::Split(dimensions::<1>(args)?[0]),
            Some(("clean", args)) => Self::Clean(dimensions(args)?),
            Some(("perspective", args)) => {
                Self::Perspective(dimensions(args).map_err(|_| perspective::invalid())?)
            }
            Some(("book", args)) => book::parse(args)?,
            Some(("compress", args)) => Self::Compress(args.parse().map_err(|_| invalid())?),
            None if text == "mono" => Self::Mono,
            None if text == "color" => Self::Color,
            None if text == "deskew" => Self::Deskew,
            _ => return Err(invalid()),
        };
        action.validate()?;
        Ok(action)
    }
}

impl PdfProcess {
    /// Проверяет параметры без открытия файла. При обработке дополнительно
    /// учитываются фактические размеры каждого листа и растра.
    pub fn validate(self) -> Result<(), ExportError> {
        let valid = match self {
            Self::Crop(sides) | Self::Clean(sides) => {
                sides.iter().all(|v| (0.0..=5080.0).contains(v)) && sides.iter().any(|v| *v > 0.0)
            }
            Self::Size(sides) => sides.iter().all(|v| (1.0..=5080.0).contains(v)),
            Self::Split(percent) => (1.0..=99.0).contains(&percent),
            Self::Perspective(corners) => return perspective::Quad::new(corners).map(drop),
            Self::Book { bend, .. } => return book::validate(bend),
            Self::Compress(q) => (1..=100).contains(&q),
            _ => true,
        };
        valid.then_some(()).ok_or_else(invalid)
    }
}

fn inside(page: &Page, sides: [f32; 4]) -> Result<Rect, ExportError> {
    let [l, t, r, b] = sides.map(|v| v * MM);
    let rect = Rect::new(l, t, page.width - l - r, page.height - t - b);
    if rect.width < 1. || rect.height < 1. {
        return Err(invalid());
    }
    Ok(rect)
}

pub(super) fn run(
    source: Source,
    order: &Order,
    cancel: &Cancel,
    progress: Progress<'_>,
    action: PdfProcess,
) -> Result<Outcome, ExportError> {
    cancel.check()?;
    action.validate()?;
    let OpenDocument::Pdf(opened) = &source.document else {
        return Err(invalid());
    };
    if order.format != Format::Pdf || order.is_printed {
        return Err(invalid());
    }
    let model = opened.session.model();
    if model.read_only.is_some()
        || model.is_signed
        || model.redacts
        || model.pages.iter().any(|p| p.may_hide_data(&p.bounds()))
    {
        return Err(ExportError::Processing(Phrase::new(
            "Для обработки нужен PDF без защиты, подписи и отметок удаления данных",
            "Processing requires an unsigned, editable PDF without pending redactions",
        )));
    }
    let pages = booklet::chosen(order.pages.as_ref(), model.pages.len())?;
    if pages.is_empty() {
        return Err(ExportError::Empty);
    }
    let bytes = source.document.write()?;
    let original_len = bytes.len();
    drop(source);
    let (file, doc) = PdfFile::open(bytes, Limits::default())?;
    let mut outcome = Outcome::default();
    let result = match action {
        PdfProcess::Crop(_) | PdfProcess::Size(_) | PdfProcess::Split(_) => {
            if matches!(action, PdfProcess::Crop(_)) {
                outcome.notes.push(Phrase::new(
                    "Содержимое за рамкой скрыто, его можно восстановить",
                    "Content outside the frame is hidden and recoverable",
                ));
            }
            frame(file, doc, &pages, action, cancel, progress)?
        }
        _ => {
            outcome.notes.push(Phrase::new(
                "Изменены пиксели сканов. Проверьте копию перед использованием",
                "Scan pixels changed. Check the copy before use",
            ));
            if matches!(action, PdfProcess::Perspective(_)) {
                outcome.notes.push(Phrase::new(
                    "Видимая часть листа ограничена четырьмя углами и растянута до размера исходного скана",
                    "The area inside the four corners fills the original scan dimensions",
                ));
            }
            if matches!(action, PdfProcess::Book { .. }) {
                outcome.notes.push(Phrase::new(
                    "Изгиб исправлен вручную. Проверьте строки у корешка на каждой обработанной странице",
                    "Book curvature was corrected manually. Check the lines near the spine on each processed page",
                ));
            }
            scan::filter(file, doc, &pages, action, cancel, progress)?
        }
    };
    if matches!(action, PdfProcess::Compress(_)) {
        outcome.before_compression = Some(original_len);
    }
    if outcome.before_compression.is_some() && result.len() >= original_len {
        outcome.notes.push(Phrase::new(
            "Копия после сжатия не стала меньше",
            "Recompression did not reduce file size",
        ));
    }
    cancel.check()?;
    outcome.files.push(Exported {
        page: None,
        bytes: result,
    });
    Ok(outcome)
}

fn frame(
    mut file: PdfFile,
    mut doc: Document,
    pages: &[usize],
    action: PdfProcess,
    cancel: &Cancel,
    progress: Progress<'_>,
) -> Result<Vec<u8>, ExportError> {
    let mut changes = Vec::new();
    for (n, &index) in pages.iter().enumerate() {
        cancel.check()?;
        progress(n, pages.len());
        let page = &doc.pages[index];
        match action {
            PdfProcess::Crop(sides) => changes.push((index, PageFrame::Crop(inside(page, sides)?))),
            PdfProcess::Size([w, h]) => changes.push((index, PageFrame::Fit(w * MM, h * MM))),
            PdfProcess::Split(percent) => {
                scan::check(page)?;
                let width = page.width * percent / 100.;
                let left = Rect::new(0., 0., width, page.height);
                let right = Rect::new(width, 0., page.width - width, page.height);
                changes.push((index + n, PageFrame::Crop(left)));
                changes.push((index + n + 1, PageFrame::Crop(right)));
            }
            _ => return Err(invalid()),
        }
    }
    if matches!(action, PdfProcess::Split(_)) {
        let mut selected = pages.iter().copied().peekable();
        let mut output = Vec::with_capacity(doc.pages.len() + pages.len());
        for (index, page) in doc.pages.into_iter().enumerate() {
            if selected.next_if_eq(&index).is_some() {
                output.push(page.clone());
            }
            output.push(page);
        }
        doc.pages = output;
        let bytes = scan::divide(&file, doc, &changes, cancel)?;
        file = PdfFile::open(bytes, Limits::default())?.0;
    }
    cancel.check()?;
    Ok(file.reframe(&changes)?)
}
