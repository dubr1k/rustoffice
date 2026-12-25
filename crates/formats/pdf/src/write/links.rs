//! Изменение ссылок с сохранением чужих элементов массива Annots и словарей.
//! Словарь и даже весь массив могут быть общими у нескольких страниц.

use hayro_interpret::hayro_syntax::object::Array;
use hayro_interpret::kurbo::Affine;
use ro_pdf::{Document, Link, LinkTarget, PageSource};
use std::collections::HashMap;

use super::page::{Sheet, Space};
use super::{STRUCTURE, annotation, bracketed, outline};
use crate::PdfError;
use crate::read::annotations::resolved;
use crate::syntax::{Entries, Update, elements};

pub(super) type Targets<'a> = (&'a Document, &'a [Option<outline::Leaf>]);

pub(super) fn changed(sheet: &Sheet<'_, '_>) -> bool {
    sheet.page.links != sheet.origin.links
        || sheet.is_whole && sheet.page.links.iter().any(numbered)
}

fn numbered(link: &Link) -> bool {
    matches!(&link.target, Some(LinkTarget::Place(place)) if place.is_numbered)
}

fn unsupported() -> PdfError {
    PdfError::Unsupported(STRUCTURE)
}

/// Возвращает список в координатах и с номерами объектов нового файла.
/// Неизменённые элементы переносятся в прежнем порядке, включая скрытые ссылки.
pub(super) fn write(
    sheet: &Sheet<'_, '_>,
    targets: Targets<'_>,
    place: Affine,
    changes: &annotation::Changes,
    space: &mut Space<'_, '_>,
    update: &mut Update,
) -> Result<Vec<Vec<u8>>, PdfError> {
    let source = sheet.source.map(|page| page.raw());
    let array = source.and_then(|raw| raw.get::<Array<'_>>("Annots"));
    let (records, dicts) = if let Some(array) = array {
        let records = elements(&bracketed(array.data())).ok_or_else(unsupported)?;
        let dicts: Vec<_> = resolved(&array).collect();
        if records.len() != dicts.len() {
            return Err(unsupported());
        }
        (records, dicts)
    } else {
        if let Some(raw) = source
            && Entries::parse(raw.data())
                .ok_or_else(unsupported)?
                .get("Annots")
                .is_some()
        {
            return Err(unsupported());
        }
        (Vec::new(), Vec::new())
    };
    let origin: HashMap<_, _> = sheet
        .origin
        .links
        .iter()
        .filter_map(|link| link.origin.map(|at| (at, link)))
        .collect();
    let mut current: HashMap<_, _> = sheet
        .page
        .links
        .iter()
        .filter_map(|link| link.origin.map(|at| (at, link)))
        .collect();
    let mut output = Vec::with_capacity(records.len());
    for (slot, raw) in changes.keep_indexed(records) {
        let Some(old) = origin.get(&slot) else {
            output.push(space.value(&raw, update)?);
            continue;
        };
        let Some(link) = current.remove(&slot) else {
            continue;
        };
        let size = (sheet.origin.width, sheet.origin.height);
        let moved = old.rect.turned_by(sheet.page.turns, size) != link.rect;
        let aimed = retargeted(sheet, old, link) || sheet.is_whole && numbered(link);
        if !moved && !aimed {
            output.push(space.value(&raw, update)?);
            continue;
        }
        let dict = dicts[slot].as_ref().ok_or_else(unsupported)?;
        let mut entries = Entries::parse(dict.data()).ok_or_else(unsupported)?;
        if moved {
            entries.set("Rect", annotation::frame(place, &link.rect).0);
            entries.remove("QuadPoints");
        }
        if aimed {
            entries.remove("A");
            entries.remove("Dest");
        }
        let raw = space.value(&entries.to_bytes(), update)?;
        let mut entries = Entries::parse(&raw).ok_or_else(unsupported)?;
        if aimed {
            aim(&mut entries, link, targets)?;
        }
        if entries.get("P").is_some() {
            entries.set("P", sheet.link);
        }
        output.push(update.add(entries.to_bytes()).into_bytes());
    }
    if !current.is_empty() {
        return Err(unsupported());
    }
    for link in sheet.page.links.iter().filter(|link| link.origin.is_none()) {
        let mut entries = Entries::default();
        entries.set("Type", "/Annot");
        entries.set("Subtype", "/Link");
        entries.set("Rect", annotation::frame(place, &link.rect).0);
        entries.set("Border", "[0 0 0]");
        entries.set("P", sheet.link);
        aim(&mut entries, link, targets)?;
        output.push(update.add(entries.to_bytes()).into_bytes());
    }
    Ok(output)
}

/// При импорте меняется система отсчёта страниц. До явной правки сохраняем
/// исходный способ перехода, в том числе именованный.
fn retargeted(sheet: &Sheet<'_, '_>, old: &Link, link: &Link) -> bool {
    if old.is_named != link.is_named {
        return true;
    }
    if let PageSource::Import(source, _) = &sheet.page.source {
        if old.is_named && link.target.is_none() {
            return false;
        }
        if let Some(LinkTarget::Place(dest)) = &old.target
            && let PageSource::File(index) = dest.page.source
        {
            let mut dest = dest.clone();
            dest.page.source = PageSource::Import(source.clone(), index);
            return link.target != Some(LinkTarget::Place(dest));
        }
    }
    old.target != link.target
}

fn aim(
    entries: &mut Entries,
    link: &Link,
    (document, leaves): Targets<'_>,
) -> Result<(), PdfError> {
    match &link.target {
        Some(LinkTarget::Web(url)) => {
            // Адрес записывается байтами, без интерпретации скобок как синтаксиса PDF.
            let hex: String = url.bytes().map(|b| format!("{b:02X}")).collect();
            entries.set("A", format!("<</S/URI/URI<{hex}>>>"));
        }
        Some(LinkTarget::Place(dest)) => {
            if let Some(address) = outline::address(document, dest, leaves)? {
                entries.set("Dest", address);
            }
        }
        _ => return Err(unsupported()),
    }
    Ok(())
}
