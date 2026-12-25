//! Превращает внешний вид пометки в вызов Form XObject поверх исходной страницы.
//! Содержимое страницы сохраняется, текст и графика остаются векторными.

use std::collections::HashSet;
use std::fmt::Write;

use hayro_interpret::hayro_syntax::object::{Array, Dict, Name, Object, ObjectIdentifier, Stream};
use hayro_interpret::kurbo::{Affine, Rect};
use ro_i18n::Phrase;
use ro_pdf::{AnnotationKind, Body, Document, Frame, TextFragment};

use super::{compact, list, ocr, set_list, start};
use crate::syntax::{Entries, Update};
use crate::{PdfError, PdfFile, content};

fn unsupported() -> PdfError {
    PdfError::Unsupported(Phrase::new(
        "для этой пометки нельзя перенести видимое содержимое в страницу без потерь",
        "cannot transfer the visible appearance of this annotation to the page without loss",
    ))
}

pub(crate) fn flatten(file: &PdfFile) -> Result<Option<Vec<u8>>, PdfError> {
    let (mut update, trailer) = start(&file.bytes, &file.pdf)?;
    for (index, page) in file.pdf.pages().iter().enumerate() {
        let raw = page.raw();
        if raw.contains_key("Annots") {
            let model = file.origin.pages.get(index).ok_or_else(unsupported)?;
            flatten_page(raw, &mut update, !model.ocr.is_empty())?;
        }
    }
    if update.is_empty() {
        return Ok(None);
    }
    let bytes = update.append(&file.bytes, &trailer);
    compact::compact(&bytes, &HashSet::new()).map(Some)
}

fn flatten_page(raw: &Dict<'_>, update: &mut Update, has_ocr: bool) -> Result<(), PdfError> {
    let array = raw.get::<Array<'_>>("Annots").ok_or_else(unsupported)?;
    let records = list(raw, "Annots");
    let mut dicts = array.iter::<Object<'_>>();
    let mut keep = Vec::new();
    let mut looks = Vec::new();
    for record in records {
        let mark = dicts
            .next()
            .and_then(Object::into_dict)
            .ok_or_else(unsupported)?;
        let kind = mark.get::<Name<'_>>("Subtype").ok_or_else(unsupported)?;
        match kind.as_str() {
            "Link" | "Widget" => keep.push(record),
            "Redact" => {
                return Err(PdfError::Unsupported(Phrase::new(
                    "сначала удалите отмеченные данные в отдельной копии",
                    "apply redactions in a separate copy first",
                )));
            }
            "Popup" | "Text" => {
                return Err(PdfError::Unsupported(Phrase::new(
                    "текст всплывающей заметки пропадёт при сведении",
                    "flattening would lose the text of a pop-up note",
                )));
            }
            "Stamp" | "FreeText" | "Square" | "Ink" | "Highlight" | "Underline" | "StrikeOut"
            | "Circle" | "Line" | "Polygon" | "PolyLine" => {
                looks.push(appearance(&mark).ok_or_else(unsupported)?);
            }
            _ => return Err(unsupported()),
        }
    }
    if dicts.next().is_some() {
        return Err(unsupported());
    }
    if looks.is_empty() {
        return Ok(());
    }

    // Не меняем словари, общие с другими страницами. Имена могут уже быть заняты.
    let known = ocr::resources(raw);
    let mut resources = content::unfolded(&known).ok_or_else(unsupported)?;
    let mut objects = match resources.get("XObject") {
        Some(data) => Entries::parse(data).ok_or_else(unsupported)?,
        None => Entries::default(),
    };
    let used = known.get::<Dict<'_>>("XObject").unwrap_or_default();
    let mut index = 0;
    let mut drawing = String::from("\nQ\n");
    for (item, matrix) in looks {
        let name = loop {
            index += 1;
            let name = format!("RoMark{index}");
            if !used.contains_key(name.as_str()) {
                break name;
            }
        };
        objects.set(&name, item);
        let [a, d, x, y] = matrix;
        writeln!(
            drawing,
            "q {a:.10} 0 0 {d:.10} {x:.10} {y:.10} cm /{name} Do Q"
        )
        .map_err(|_| unsupported())?;
    }
    resources.set("XObject", objects.to_bytes());
    let mut entries = Entries::parse(raw.data()).ok_or_else(unsupported)?;
    entries.set("Resources", resources.to_bytes());
    set_list(&mut entries, "Annots", &keep);
    // Изменения матрицы и отсечения в исходных потоках не должны перейти на пометки.
    wrap_content(
        raw,
        &mut entries,
        update,
        b"q\n",
        drawing.as_bytes(),
        has_ocr,
    )?;
    let id = raw.obj_id().ok_or_else(unsupported)?;
    let generation = u16::try_from(id.gen_number).map_err(|_| unsupported())?;
    update.replace((id.obj_number, generation), entries.to_bytes());
    Ok(())
}

pub(super) fn wrap(
    raw: &Dict<'_>,
    entries: &mut Entries,
    update: &mut Update,
    prefix: &[u8],
    suffix: &[u8],
) -> Result<(), PdfError> {
    wrap_content(raw, entries, update, prefix, suffix, false)
}

fn wrap_content(
    raw: &Dict<'_>,
    entries: &mut Entries,
    update: &mut Update,
    prefix: &[u8],
    suffix: &[u8],
    has_ocr: bool,
) -> Result<(), PdfError> {
    let mut parts = vec![update.add_stream(Entries::default(), prefix).into_bytes()];
    if let Some(value) = entries.get("Contents") {
        if let Some(array) = raw.get::<Array<'_>>("Contents") {
            let contents = list(raw, "Contents");
            if contents.len() != array.raw_iter().count() {
                return Err(unsupported());
            }
            parts.extend(contents);
        } else if raw.get::<Stream<'_>>("Contents").is_some() {
            parts.push(value.to_vec());
        } else {
            return Err(unsupported());
        }
    }
    parts.push(update.add_stream(Entries::default(), suffix).into_bytes());
    if has_ocr {
        // У проверенного слоя OCR внешняя пара потоков должна остаться
        // на краях. После невидимых букв нельзя добавлять видимый текст.
        if parts.len() < 4 {
            return Err(unsupported());
        }
        let last = parts.len() - 1;
        parts.swap(0, 1);
        parts.swap(last - 1, last);
    }
    set_list(entries, "Contents", &parts);
    Ok(())
}

/// Координаты BBox проходят через собственную матрицу формы, а получившийся
/// прямоугольник вписывается в Rect пометки. Поворот листа действует на оба.
fn appearance(mark: &Dict<'_>) -> Option<(String, [f64; 4])> {
    // Не делаем видимым скрытое, не меняем поведение слоёв и обсуждений.
    if mark.get::<i32>("F").unwrap_or(0) & (1 | 2 | 8 | 16 | 32 | 256) != 0
        || ["OC", "Popup", "IRT", "A", "AA", "StructParent"]
            .iter()
            .any(|key| mark.contains_key(*key))
    {
        return None;
    }
    let look = mark.get::<Dict<'_>>("AP")?;
    let id = look.get_ref("N")?;
    let stream = look.get::<Stream<'_>>("N")?;
    let form = stream.dict();
    if form.get::<Name<'_>>("Subtype")?.as_str() != "Form" || !form.contains_key("Resources") {
        return None;
    }
    let bounds = |dict: &Dict<'_>, name: &str| {
        let [x0, y0, x1, y1] = dict.get::<[f64; 4]>(name)?;
        Some(Rect::new(x0, y0, x1, y1).abs())
    };
    let matrix = if form.contains_key("Matrix") {
        Affine::new(form.get::<[f64; 6]>("Matrix")?)
    } else {
        Affine::IDENTITY
    };
    let source = matrix.transform_rect_bbox(bounds(form, "BBox")?);
    let target = bounds(mark, "Rect")?;
    let a = target.width() / source.width();
    let d = target.height() / source.height();
    let map = [a, d, target.x0 - a * source.x0, target.y0 - d * source.y0];
    if !map.iter().all(|n| n.is_finite() && n.abs() < 1e10) || a < 1e-8 || d < 1e-8 {
        return None;
    }
    Some((format!("{} {} R", id.obj_number, id.gen_number), map))
}

/// До сведения в тексте страницы нет пометок. Каждый вызов новой формы
/// RustOffice добавляет ровно её строки вслед за прежним содержимым.
/// Ожидания строим по Contents, независимо от букв в потоке внешнего вида.
pub(crate) fn verify_flattened(file: &PdfFile, actual: &Document) -> Result<(), PdfError> {
    let mut expected = file.origin.clone();
    for (index, page) in expected.pages.iter_mut().enumerate() {
        let failed = || PdfError::Verification { page: index };
        for mark in page.annotations.drain(..) {
            // Body::Text восстанавливается лишь у своих надписей без RichText.
            let (AnnotationKind::TextBox, Body::Text(style), Some((id, generation))) =
                (mark.kind, mark.body, mark.origin)
            else {
                continue;
            };
            let id = ObjectIdentifier::new(id, i32::from(generation));
            let dict = file.pdf.xref().get::<Dict<'_>>(id).ok_or_else(failed)?;
            if dict.get::<i32>("RustOfficeTextVersion") != Some(2)
                || mark.contents.trim().is_empty()
            {
                continue;
            }
            let stream = dict
                .get::<Dict<'_>>("AP")
                .and_then(|look| look.get::<Stream<'_>>("N"))
                .ok_or_else(failed)?;
            let font = stream
                .dict()
                .get::<Dict<'_>>("Resources")
                .and_then(|resources| resources.get::<Dict<'_>>("Font"))
                .and_then(|fonts| fonts.get::<Dict<'_>>("RoText"))
                .ok_or_else(failed)?;
            if font
                .get::<Name<'_>>("Subtype")
                .is_none_or(|kind| kind.as_str() != "Type0")
                || !font.contains_key("ToUnicode")
            {
                return Err(failed());
            }
            let frame = Frame::new(&mark.rect, style.turns);
            for line in style.lines(&mark.contents, frame.width) {
                let text = line
                    .text
                    .trim()
                    .replace('\t', "    ")
                    .replace(['\u{a0}', '\u{202f}'], " ");
                if text.is_empty() {
                    continue;
                }
                let found = actual
                    .pages
                    .get(index)
                    .and_then(|sheet| sheet.text.get(page.text.len()))
                    .ok_or_else(failed)?;
                if !found.rect.intersects(&mark.rect) {
                    return Err(failed());
                }
                page.text.push(TextFragment {
                    text,
                    rect: mark.rect,
                });
            }
        }
    }
    super::verify(&expected, actual)
}
