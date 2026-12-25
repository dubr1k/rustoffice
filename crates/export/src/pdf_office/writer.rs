//! Правимый текст страниц, разрывы и видимые фрагменты с иллюстрациями.

use std::sync::Arc;

use image::{RgbaImage, imageops};
use ro_i18n::Phrase;
use ro_pdf::{AnnotationKind, Page, Rect};
use ro_render_pdf::{Image, Renderer};
use ro_writer::{Operation, Paragraph, ParagraphId, Position, WriterSession, WriterTransaction};

use super::{Pages, Pictures};
use crate::ExportError;

struct Illustration {
    at: ParagraphId,
    pixels: (u32, u32),
    bytes: Arc<[u8]>,
    label: String,
}

struct Draft {
    next: u32,
    start: usize,
    max_picture_height: f32,
    paragraphs: Vec<Operation>,
    illustrations: Vec<Illustration>,
    pictures: Pictures,
}

impl Draft {
    fn paragraph(&mut self, text: &str, page_break: bool) -> ParagraphId {
        let id = ParagraphId(self.next);
        self.next += 1;
        let mut paragraph = Paragraph::new(id, text);
        paragraph.format.space_after = Some(0);
        paragraph.format.page_break_before = page_break.then_some(true);
        self.paragraphs.push(Operation::Insert {
            index: self.start + self.paragraphs.len(),
            paragraph: Box::new(paragraph),
        });
        id
    }

    fn image(
        &mut self,
        image: Image,
        area: Rect,
        label: String,
        page_break: bool,
    ) -> Result<(), ExportError> {
        // Размер на бумаге не зависит от разрешения растра. У скана оставляем
        // место под строку с рисунком, чтобы он не вытолкнул следующую страницу.
        let scale = (4.0_f32 / 3.0).min(self.max_picture_height / area.height);
        let side = |length: f32| (length * scale).round().max(1.0) as u32;
        let at = self.paragraph("", page_break);
        self.illustrations.push(Illustration {
            at,
            pixels: (side(area.width), side(area.height)),
            bytes: self.pictures.png(&image)?,
            label,
        });
        Ok(())
    }
}

fn regions(page: &Page) -> Vec<Rect> {
    let stamps = page
        .annotations
        .iter()
        .filter(|mark| mark.kind == AnnotationKind::Stamp)
        .map(|mark| mark.rect);
    let mut areas: Vec<_> = page
        .images
        .iter()
        .copied()
        .chain(stamps)
        .filter_map(|rect| rect.intersection(&page.bounds()))
        .filter(|rect| rect.width >= 1.0 && rect.height >= 1.0)
        .collect();
    areas.sort_by(|a, b| a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x)));
    areas.dedup();
    areas
}

fn crop(image: &RgbaImage, bounds: Rect, area: Rect) -> Image {
    let x = image.width() as f32 / bounds.width;
    let y = image.height() as f32 / bounds.height;
    let left = ((area.x * x).floor() as u32).min(image.width() - 1);
    let top = ((area.y * y).floor() as u32).min(image.height() - 1);
    let right = ((area.right() * x).ceil() as u32).clamp(left + 1, image.width());
    let bottom = ((area.bottom() * y).ceil() as u32).clamp(top + 1, image.height());
    let cropped = imageops::crop_imm(image, left, top, right - left, bottom - top).to_image();
    Image {
        width: cropped.width() as usize,
        height: cropped.height() as usize,
        pixels: cropped.into_raw(),
    }
}

pub(super) fn build(
    input: &Pages<'_>,
    session: &mut WriterSession,
) -> Result<Vec<Phrase>, ExportError> {
    let blank = session.model().paragraphs();
    let first = blank.first().ok_or(ExportError::Empty)?;
    let setup = &session.model().section_at(first.id).page;
    let height = setup
        .height
        .saturating_sub(setup.margin_top)
        .saturating_sub(setup.margin_bottom);
    // В шаблоне Word высота задана в двадцатых долях пункта, у рисунка — в пикселях при 96 dpi.
    let max_picture_height = (height as f32 / 20.0 - 20.0).max(1.0) * (4.0 / 3.0);
    let mut draft = Draft {
        next: blank.iter().map(|p| p.id.0).max().map_or(0, |id| id + 1),
        start: blank.len(),
        max_picture_height,
        paragraphs: Vec::new(),
        illustrations: Vec::new(),
        pictures: Pictures::new(),
    };
    let mut renderer: Option<Renderer> = None;
    let mut scans = false;
    for index in 0..input.numbers.len() {
        let page = input.page(index)?;
        let text = crate::pdf_text::reading_order(page);
        let scan = text.trim().is_empty();
        let areas = regions(page);
        if !scan {
            for (line, content) in text.lines().enumerate() {
                draft.paragraph(content, index > 0 && line == 0);
            }
            if areas.is_empty() {
                continue;
            }
        }
        let painter = match &renderer {
            Some(known) => known,
            None => renderer.insert(input.renderer()?),
        };
        let image = painter.page(index, input.order.dpi as f32 / 72.0)?;
        input.cancel.check()?;
        if scan {
            scans = true;
            draft.image(image, page.bounds(), input.label(index), index > 0)?;
        } else {
            // Снимок видимой области исключает скрытые при обрезке пиксели.
            let raw = RgbaImage::from_raw(image.width as u32, image.height as u32, image.pixels)
                .ok_or(ExportError::Picture)?;
            for area in areas {
                input.cancel.check()?;
                draft.image(
                    crop(&raw, page.bounds(), area),
                    area,
                    input.label(index),
                    false,
                )?;
            }
        }
    }
    draft
        .paragraphs
        .extend(blank.iter().map(|p| Operation::Remove { paragraph: p.id }));
    let label = Phrase::new("Страницы PDF", "PDF pages");
    session
        .commit(WriterTransaction::new(label, draft.paragraphs))
        .map_err(ExportError::Writer)?;
    for item in draft.illustrations {
        input.cancel.check()?;
        let edit = session
            .model()
            .insert_picture(
                Position::new(item.at, 0),
                item.bytes,
                item.pixels,
                1,
                &item.label,
            )
            .map_err(ExportError::Writer)?;
        session.commit(edit).map_err(ExportError::Writer)?;
    }
    let mut notes = vec![Phrase::new(
        "Проверьте порядок текста и разрывы страниц. Рисунки идут после текста страницы, исходная вёрстка, таблицы и пометки могут отличаться",
        "Check text order and page breaks. Pictures follow each page's text. Layout, tables and annotations may differ",
    )];
    if scans {
        notes.push(Phrase::new(
            "Страницы без текста перенесены как изображения. Для правки текста сначала подтвердите распознавание в PDF",
            "Pages without text are images. Confirm OCR in the PDF first to edit their text",
        ));
    }
    Ok(notes)
}
