//! Изменение видимой рамки без растрирования исходного листа.

use hayro_interpret::kurbo::Rect as BoxRect;
use ro_codecs::Limits;
use ro_i18n::Phrase;
use ro_pdf::Rect;
use std::collections::{HashMap, HashSet};

use super::{flatten, start};
use crate::{PdfError, PdfFile, read::geometry::to_page, syntax::Entries};

#[derive(Debug, Clone, Copy)]
pub enum PageFrame {
    /// Видимая область в пунктах от левого верхнего угла с учётом поворота.
    Crop(Rect),
    /// Вписать видимую часть в новый лист, сохраняя пропорции.
    Fit(f32, f32),
}

fn invalid() -> PdfError {
    PdfError::Unsupported(Phrase::new(
        "не удалось безопасно изменить границы листа",
        "cannot safely change page bounds",
    ))
}

fn box_string(b: BoxRect) -> String {
    format!("[{:.6} {:.6} {:.6} {:.6}]", b.x0, b.y0, b.x1, b.y1)
}

pub(crate) fn reframe(
    file: &PdfFile,
    changes: &[(usize, PageFrame)],
    limits: Limits,
) -> Result<Vec<u8>, PdfError> {
    if let Some(reason) = file.origin.read_only {
        return Err(PdfError::Unsupported(reason));
    }
    if file.origin.is_signed || changes.is_empty() || changes.len() > file.origin.pages.len() {
        return Err(invalid());
    }
    let mut ids = HashSet::new();
    for page in file.pdf.pages().iter() {
        let id = page.raw().obj_id().ok_or_else(invalid)?;
        if !ids.insert(id.obj_number) {
            return Err(invalid());
        }
    }
    let (mut update, trailer) = start(&file.bytes, &file.pdf)?;
    let mut sizes = HashMap::new();
    for &(index, change) in changes {
        let page = file.origin.pages.get(index).ok_or_else(invalid)?;
        let source = file.pdf.pages().get(index).ok_or_else(invalid)?;
        let raw = source.raw();
        let mut entries = Entries::parse(raw.data()).ok_or_else(invalid)?;
        if page.may_hide_data(&page.bounds()) || !page.ocr.is_empty() {
            return Err(PdfError::Unsupported(Phrase::new(
                "сначала примените удаление данных или выберите лист без слоя OCR RustOffice",
                "apply redactions first or select a page without a RustOffice OCR layer",
            )));
        }
        let inverse = to_page(source).inverse();
        let original = |rect: Rect| {
            inverse.transform_rect_bbox(BoxRect::new(
                rect.x.into(),
                rect.y.into(),
                rect.right().into(),
                rect.bottom().into(),
            ))
        };
        let (width, height) = match change {
            PageFrame::Crop(area) => {
                if !area.is_finite()
                    || area.x < 0.
                    || area.y < 0.
                    || area.right() > page.width + 0.001
                    || area.bottom() > page.height + 0.001
                {
                    return Err(invalid());
                }
                entries.set("CropBox", box_string(original(area)));
                (area.width, area.height)
            }
            PageFrame::Fit(w, h) => {
                if page.has_form_data
                    || raw.contains_key("Annots")
                    || ["ArtBox", "TrimBox", "BleedBox", "VP"]
                        .iter()
                        .any(|key| raw.contains_key(*key))
                {
                    return Err(PdfError::Unsupported(Phrase::new(
                        "изменение размера сдвинет пометки, ссылки, поля формы или печатные метки",
                        "resizing would displace annotations, links, fields or print marks",
                    )));
                }
                let (tw, th) = if page.rotation % 180 == 0 {
                    (w, h)
                } else {
                    (h, w)
                };
                let (tw, th) = (f64::from(tw), f64::from(th));
                let b = original(page.bounds());
                let scale = (tw / b.width()).min(th / b.height());
                let x = (tw - b.width() * scale) * 0.5 - scale * b.x0;
                let y = (th - b.height() * scale) * 0.5 - scale * b.y0;
                if !scale.is_finite() || scale <= 0.0 {
                    return Err(invalid());
                }
                // Отсечение до добавления полей не даёт выйти наружу ранее скрытым областям.
                let prefix = format!(
                    "q\n{scale:.10} 0 0 {scale:.10} {x:.8} {y:.8} cm\n{:.8} {:.8} {:.8} {:.8} re W n\n",
                    b.x0,
                    b.y0,
                    b.width(),
                    b.height()
                );
                flatten::wrap(raw, &mut entries, &mut update, prefix.as_bytes(), b"\nQ\n")
                    .map_err(|_| invalid())?;
                // Текст «М 1:50» на уменьшенном чертеже уже не достоверен.
                if (scale - 1.).abs() > 1e-8 {
                    entries.set("RustOfficeDrawingResized", "1");
                }
                let target = box_string(BoxRect::new(0., 0., tw, th));
                entries.set("CropBox", target.clone());
                entries.set("MediaBox", target);
                (w, h)
            }
        };
        if ![width, height]
            .iter()
            .all(|side| (1.0..=14400.0).contains(side))
            || sizes.insert(index, (width, height)).is_some()
        {
            return Err(invalid());
        }
        let id = raw.obj_id().ok_or_else(invalid)?;
        let generation = u16::try_from(id.gen_number).map_err(|_| invalid())?;
        update.replace((id.obj_number, generation), entries.to_bytes());
    }
    let bytes = update.append(&file.bytes, &trailer);
    let (_, actual) = PdfFile::open(bytes.clone(), limits)?;
    if actual.pages.len() != file.origin.pages.len() {
        return Err(invalid());
    }
    for (index, (before, after)) in file.origin.pages.iter().zip(&actual.pages).enumerate() {
        let (w, h) = sizes
            .get(&index)
            .copied()
            .unwrap_or((before.width, before.height));
        if (w - after.width).abs() > 0.02
            || (h - after.height).abs() > 0.02
            || before.rotation != after.rotation
            || (!sizes.contains_key(&index) && before != after)
        {
            return Err(PdfError::Verification { page: index });
        }
    }
    Ok(bytes)
}
