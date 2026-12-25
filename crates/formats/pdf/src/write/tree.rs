//! Новый состав страниц. Дерево записывается одним узлом, каждая страница
//! хранит свойства, которые раньше наследовала.

use std::collections::HashSet;
use std::sync::Arc;

use hayro_interpret::hayro_syntax::Pdf;
use ro_pdf::{Document, Import, Page, PageSource};

use super::catalog::Catalog;
use super::copier::Copier;
use super::outline::Leaf;
use super::page::{Sheet, Space, transform};
use super::{STRUCTURE, compact, labels};
use crate::syntax::{Entries, ObjectId, Update};
use crate::{PdfError, PdfFile};

/// Стоят ли в документе ровно страницы файла в прежнем порядке.
pub(super) fn is_kept(file: &PdfFile, document: &Document) -> bool {
    let count = file.origin.pages.len();
    let mut pages = document.pages.iter().enumerate();
    document.pages.len() == count
        && pages.all(|(index, page)| page.source == PageSource::File(index))
}

/// Файл, из которого берутся страницы, и номера, под которыми они записаны.
struct Opened<'d> {
    import: &'d Arc<Import>,
    pdf: Pdf,
}

/// Записывает страницы и дерево. Возвращает записанные страницы и объекты,
/// которым в файле больше не место: пусто, если ни одна страница не удалена.
pub(super) fn write(
    file: &PdfFile,
    document: &Document,
    catalog: &mut Catalog<'_>,
    update: &mut Update,
) -> Result<(Vec<Option<Leaf>>, HashSet<ObjectId>), PdfError> {
    let unsupported = || PdfError::Unsupported(STRUCTURE);
    let sources = file.pdf.pages();
    let tree = catalog.root.get_ref("Pages").ok_or_else(unsupported)?;
    let parent = format!("{} {} R", tree.obj_number, tree.gen_number);

    let mut opened: Vec<Opened<'_>> = Vec::new();
    for page in &document.pages {
        if let PageSource::Import(import, _) = &page.source
            && !opened.iter().any(|known| Arc::ptr_eq(known.import, import))
        {
            let pdf = Pdf::new(Arc::new(Arc::clone(&import.bytes)));
            let pdf = pdf.map_err(|_| PdfError::malformed("inserted file"))?;
            opened.push(Opened { import, pdf });
        }
    }
    let mut copiers: Vec<Copier<'_>> = Vec::new();
    for known in &opened {
        let mut copier = Copier::new(known.pdf.xref());
        // Ссылка на страницу, которую не вставили, потянула бы за собой её и
        // всё дерево чужого файла.
        for page in known.pdf.pages().iter() {
            if let Some(id) = page.raw().obj_id() {
                copier.leave((id.obj_number, id.gen_number));
            }
        }
        copiers.push(copier);
    }
    // Номера страниц нужны заранее: на них ведут ссылки с соседних.
    let mut numbers = Vec::with_capacity(document.pages.len());
    let mut used = HashSet::new();
    for page in &document.pages {
        let own = match &page.source {
            PageSource::File(index) => {
                let id = sources.get(*index).ok_or_else(unsupported)?.raw().obj_id();
                let id =
                    id.and_then(|id| Some((id.obj_number, u16::try_from(id.gen_number).ok()?)));
                id.filter(|id| used.insert(*id))
            }
            _ => None,
        };
        let id = own.unwrap_or_else(|| (update.reserve(), 0));
        if let PageSource::Import(import, index) = &page.source
            && let Some(at) = place(&opened, import)
            && let Some(source) = opened[at].pdf.pages().get(*index)
            && let Some(known) = source.raw().obj_id()
        {
            copiers[at].assign((known.obj_number, known.gen_number), id.0);
        }
        numbers.push(id);
    }

    let blank = Page::default();
    let mut kids = Vec::with_capacity(numbers.len());
    // Ссылка может вести и вперёд. Номера объектов и повороты нужны до записи
    // первой страницы.
    let mut leaves = Vec::with_capacity(numbers.len());
    for (page, &id) in document.pages.iter().zip(&numbers) {
        let source = match &page.source {
            PageSource::File(index) => sources.get(*index),
            PageSource::Import(import, index) => {
                let at = place(&opened, import).ok_or_else(unsupported)?;
                opened[at].pdf.pages().get(*index)
            }
            PageSource::Blank => None,
        };
        leaves.push(Some(Leaf {
            id,
            to_page: transform(source, page, page.turns),
        }));
    }
    let text_font = super::text_look::TextFont::build(document.pages.iter(), update)?;
    for (page, id) in document.pages.iter().zip(numbers) {
        let link = format!("{} {} R", id.0, id.1);
        let mut sheet = Sheet {
            source: None,
            origin: &blank,
            page,
            link: &link,
            is_whole: true,
            text_font: &text_font,
            targets: Some((document, &leaves)),
        };
        let entries = match &page.source {
            PageSource::File(index) => {
                sheet.source = sources.get(*index);
                sheet.origin = file.origin.pages.get(*index).ok_or_else(unsupported)?;
                sheet.write(&mut Space::Own, update)?
            }
            PageSource::Import(import, index) => {
                let at = place(&opened, import).ok_or_else(unsupported)?;
                let source = opened[at].pdf.pages().get(*index);
                sheet.source = Some(source.ok_or_else(unsupported)?);
                sheet.origin = import.pages.get(*index).ok_or_else(unsupported)?;
                sheet.write(&mut Space::Import(&mut copiers[at]), update)?
            }
            PageSource::Blank => sheet.write(&mut Space::Own, update)?,
        };
        let mut entries = entries.unwrap_or_default();
        entries.set("Type", "/Page");
        entries.set("Parent", parent.as_str());
        update.replace(id, entries.to_bytes());
        kids.push(link);
    }
    for copier in &mut copiers {
        copier.finish(update)?;
    }

    let mut node = Entries::default();
    node.set("Type", "/Pages");
    node.set("Count", kids.len().to_string());
    node.set("Kids", format!("[{}]", kids.join(" ")));
    let generation = |value: i32| u16::try_from(value).map_err(|_| unsupported());
    let id = (tree.obj_number, generation(tree.gen_number)?);
    update.replace(id, node.to_bytes());
    if let Some(labels) = labels::write(&catalog.root, sources.len(), document) {
        catalog.set("PageLabels", labels);
    }

    let kept: HashSet<usize> = document
        .pages
        .iter()
        .filter_map(|page| match page.source {
            PageSource::File(index) => Some(index),
            _ => None,
        })
        .collect();
    let split = |is_wanted: bool| {
        let pages = sources.iter().enumerate();
        let kept = &kept;
        pages
            .filter(move |(index, _)| kept.contains(index) == is_wanted)
            .map(|(_, page)| page)
    };
    Ok((leaves, compact::leaving(split(false), split(true))))
}

fn place(opened: &[Opened<'_>], import: &Arc<Import>) -> Option<usize> {
    let mut known = opened.iter();
    known.position(|known| Arc::ptr_eq(known.import, import))
}
