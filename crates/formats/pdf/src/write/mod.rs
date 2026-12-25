//! Перенос изменений документа в новую редакцию объектов файла.

mod annotation;
mod catalog;
mod compact;
mod copier;
mod field_look;
mod flatten;
mod form;
mod frame;
mod labels;
mod links;
mod look;
mod ocr;
mod outline;
mod page;
pub(crate) mod picture;
mod plain;
mod redact;
mod text_look;
mod tree;
mod verify;

use std::collections::HashSet;
use std::sync::Arc;

use hayro_interpret::hayro_syntax::Pdf;
use hayro_interpret::hayro_syntax::object::{Array, Dict, Object, ObjectIdentifier};
use ro_i18n::Phrase;
use ro_pdf::{Document, Import, Page, PageSource};

use crate::syntax::{Entries, Trailer, Update, elements};
use crate::{PdfError, PdfFile, properties};

use catalog::Catalog;
pub(crate) use flatten::{flatten, verify_flattened};
pub use frame::PageFrame;
pub(crate) use frame::reframe;
pub(crate) use look::{OWN_INK, OWN_TEXT};
pub(crate) use ocr::restore as restore_ocr;
use outline::Leaf;
use page::{Sheet, Space};
pub(crate) use plain::plain;
pub(crate) use redact::redact;
pub(crate) use verify::{verify, verify_rest};

const STRUCTURE: Phrase = Phrase::new("структура этой страницы", "the structure of this page");

/// Возвращает `None`, если документ не изменился.
pub(crate) fn save(file: &PdfFile, document: &Document) -> Result<Option<Vec<u8>>, PdfError> {
    // Перед удалением отмеченного каждая страница получает свои ресурсы:
    // общие сохранили бы удалённое.
    let is_kept = tree::is_kept(file, document) && !document.redacts;
    let has_outline = outline::is_changed(&file.origin, document, is_kept);
    let has_fields = form::is_changed(&file.origin, document);
    let has_properties = document.properties != file.origin.properties;
    let is_same = document.pages == file.origin.pages && !has_outline && !document.redacts;
    if is_same && !has_fields && !has_properties {
        return Ok(None);
    }
    if let Some(reason) = document.read_only {
        return Err(PdfError::Unsupported(reason));
    }
    let (mut update, mut trailer) = start(&file.bytes, &file.pdf)?;
    let mut catalog = Catalog::open(&file.pdf)?;
    let (leaves, leaving) = if is_kept {
        let pages = document.pages.iter().enumerate();
        let leaves = leaves(file, document);
        change(
            &file.pdf,
            &file.origin.pages,
            pages,
            Some((document, &leaves)),
            &mut update,
        )?;
        (leaves, HashSet::new())
    } else {
        tree::write(file, document, &mut catalog, &mut update)?
    };
    form::write(&file.pdf, &file.origin, &document.fields, &mut update)?;
    if has_fields {
        form::keep_looks(&file.pdf, &mut catalog, &mut update);
    }
    if has_outline {
        let (pdf, origin) = (&file.pdf, &file.origin);
        outline::write(pdf, origin, document, &leaves, &mut catalog, &mut update)?;
    }
    let changed = (&file.origin.properties, &document.properties);
    if has_properties {
        let trailer = &mut trailer;
        let packet = properties::write(&file.pdf, &catalog.root, changed, trailer, &mut update)?;
        if let Some(packet) = packet {
            catalog.set("Metadata", packet);
        }
    }
    catalog.write(&mut update);
    if update.is_empty() {
        return Ok(None);
    }
    let bytes = update.append(&file.bytes, &trailer);
    // Прежние сведения, строки и изображения остались бы в файле и после
    // удаления.
    let is_edited = document.pages.iter().any(|page| {
        let origin = match &page.source {
            PageSource::File(index) => file.origin.pages.get(*index),
            PageSource::Import(import, index) => import.pages.get(*index),
            PageSource::Blank => None,
        };
        page.has_content_edits()
            || origin.is_some_and(|known| !known.ocr.is_empty() && page.ocr != known.ocr)
    });
    match leaving.is_empty() && !is_edited && !changed.1.loses(changed.0) {
        true => Ok(Some(bytes)),
        false => compact::compact(&bytes, &leaving).map(Some),
    }
}

/// Файл с прежним составом страниц и пометками документа. По нему рисуются
/// страницы, порядок и поворот им задаёт окно. `None` — подходит исходный файл.
pub(crate) fn marked(
    file: &PdfFile,
    document: &Document,
    import: Option<&Arc<Import>>,
) -> Result<Option<Vec<u8>>, PdfError> {
    // Поворот задаёт окно, поэтому рамки возвращаются к исходной странице.
    let marks = |page: &Page, origin: Option<&Page>| {
        let mut annotations = page.annotations.clone();
        for annotation in &mut annotations {
            let back = (4 - page.turns % 4) % 4;
            annotation.rect = annotation.rect.turned_by(back, (page.width, page.height));
        }
        Page {
            annotations,
            ocr: origin.map(|page| page.ocr.clone()).unwrap_or_default(),
            width: origin.map_or(0.0, |page| page.width),
            height: origin.map_or(0.0, |page| page.height),
            line_edits: page.line_edits.clone(),
            image_edits: page.image_edits.clone(),
            ..Page::default()
        }
    };
    let own = document.pages.iter().filter_map(|page| match &page.source {
        PageSource::File(index) if import.is_none() => {
            Some((*index, marks(page, file.origin.pages.get(*index))))
        }
        PageSource::Import(known, index) if import.is_some_and(|one| Arc::ptr_eq(one, known)) => {
            Some((*index, marks(page, known.pages.get(*index))))
        }
        _ => None,
    });
    let own: Vec<(usize, Page)> = own.collect();
    let pages = own.iter().map(|(index, page)| (*index, page));
    let is_own = import.is_none();
    let rewrite = |bytes: &[u8], pdf: &Pdf, origins: &[Page]| {
        let (mut update, trailer) = start(bytes, pdf)?;
        change(pdf, origins, pages, None, &mut update)?;
        if is_own {
            form::write(pdf, &file.origin, &document.fields, &mut update)?;
        }
        Ok((!update.is_empty()).then(|| update.append(bytes, &trailer)))
    };
    match import {
        None => rewrite(&file.bytes, &file.pdf, &file.origin.pages),
        Some(import) => {
            let pdf = Pdf::new(Arc::new(Arc::clone(&import.bytes)));
            let pdf = pdf.map_err(|_| PdfError::malformed("inserted file"))?;
            rewrite(&import.bytes, &pdf, &import.pages)
        }
    }
}

/// Страницы, которые остались на прежних местах.
fn leaves(file: &PdfFile, document: &Document) -> Vec<Option<Leaf>> {
    let sources = file.pdf.pages().iter();
    let pages = document.pages.iter().zip(sources);
    pages
        .map(|(page, source)| {
            let id = source.raw().obj_id()?;
            Some(Leaf {
                id: (id.obj_number, u16::try_from(id.gen_number).ok()?),
                to_page: page::transform(Some(source), page, page.turns),
            })
        })
        .collect()
}

/// Записывает изменённые страницы на прежние места.
fn change<'p>(
    pdf: &Pdf,
    origins: &[Page],
    pages: impl Iterator<Item = (usize, &'p Page)> + Clone,
    targets: Option<links::Targets<'_>>,
    update: &mut Update,
) -> Result<(), PdfError> {
    let unsupported = || PdfError::Unsupported(STRUCTURE);
    let text_font = text_look::TextFont::build(pages.clone().map(|(_, page)| page), update)?;
    for (index, page) in pages {
        let origin = origins.get(index).ok_or_else(unsupported)?;
        let is_same = page.annotations == origin.annotations
            && (targets.is_none() || page.links == origin.links)
            && page.ocr == origin.ocr
            && !page.has_content_edits();
        if is_same && page.turns == 0 {
            continue;
        }
        let source = pdf.pages().get(index).ok_or_else(unsupported)?;
        let id = source.raw().obj_id().ok_or_else(unsupported)?;
        let generation = u16::try_from(id.gen_number).map_err(|_| unsupported())?;
        let sheet = Sheet {
            source: Some(source),
            origin,
            page,
            link: &format!("{} {generation} R", id.obj_number),
            is_whole: false,
            text_font: &text_font,
            targets,
        };
        if let Some(entries) = sheet.write(&mut Space::Own, update)? {
            update.replace((id.obj_number, generation), entries.to_bytes());
        }
    }
    Ok(())
}

fn start(bytes: &[u8], pdf: &Pdf) -> Result<(Update, Trailer), PdfError> {
    let damaged = || PdfError::malformed("trailer");
    let trailer = Trailer::read(bytes).ok_or_else(damaged)?;
    let next = free_number(pdf, &trailer).ok_or_else(damaged)?;
    Ok((Update::new(next), trailer))
}

/// Номер, после которого в файле нет объектов.
fn free_number(pdf: &Pdf, trailer: &Trailer) -> Option<u32> {
    const CHECKED: u32 = 64;
    let mut next = trailer.size()?;
    let taken = |number: u32| {
        let id = ObjectIdentifier::new(number, 0);
        pdf.xref().get::<Object<'_>>(id).is_some()
    };
    while let Some(busy) = (next..next.checked_add(CHECKED)?)
        .rev()
        .find(|at| taken(*at))
    {
        next = busy + 1;
    }
    Some(next)
}

/// Элементы массива страницы, записанного на месте или по ссылке.
fn list(dict: &Dict<'_>, key: &str) -> Vec<Vec<u8>> {
    dict.get::<Array<'_>>(key)
        .and_then(|list| elements(&bracketed(list.data())))
        .unwrap_or_default()
}

/// Библиотека отдаёт содержимое массива без скобок.
fn bracketed(data: &[u8]) -> Vec<u8> {
    let data = data.trim_ascii();
    if data.starts_with(b"[") {
        return data.to_vec();
    }
    let mut output = b"[".to_vec();
    output.extend_from_slice(data);
    output.extend_from_slice(b"\n]");
    output
}

/// Записывает массив прямо в словарь страницы. Отдельный объект с прежним
/// массивом могут использовать и другие страницы, поэтому он не меняется.
fn set_list(entries: &mut Entries, key: &str, list: &[Vec<u8>]) {
    let mut value = b"[".to_vec();
    value.extend_from_slice(&list.join(&b' '));
    value.push(b']');
    entries.set(key, value);
}
