//! Закладки. Список связывается заново, остальные свойства каждой закладки
//! файла копируются без изменения.

use hayro_interpret::hayro_syntax::Pdf;
use hayro_interpret::hayro_syntax::object::{Dict, ObjectIdentifier};
use hayro_interpret::kurbo::{Affine, Point};
use ro_pdf::{Bookmark, Destination, Document, LinkTarget};

use super::STRUCTURE;
use super::catalog::Catalog;
use crate::PdfError;
use crate::syntax::{Entries, Update, text_string};

/// Записанная страница: её объект и перевод координат файла в координаты
/// страницы.
pub(super) struct Leaf {
    pub id: (u32, u16),
    pub to_page: Affine,
}

/// Место закладки среди остальных.
#[derive(Clone, Default)]
struct Knot {
    parent: Option<usize>,
    previous: Option<usize>,
    next: Option<usize>,
    first: Option<usize>,
    last: Option<usize>,
    /// Сколько закладок появляется при её раскрытии.
    shown: usize,
}

/// Нужно ли записывать закладки. После изменения состава страниц место,
/// заданное номером страницы, указывало бы на другую.
pub(super) fn is_changed(origin: &Document, document: &Document, is_kept: bool) -> bool {
    let numbered = |known: &Bookmark| place(known).is_some_and(|place| place.is_numbered);
    !document.has_broken_bookmarks
        && (document.bookmarks != origin.bookmarks
            || !is_kept && document.bookmarks.iter().any(numbered))
}

fn place(bookmark: &Bookmark) -> Option<&Destination> {
    match &bookmark.target {
        Some(LinkTarget::Place(place)) => Some(place),
        _ => None,
    }
}

pub(super) fn write(
    pdf: &Pdf,
    origin: &Document,
    document: &Document,
    leaves: &[Option<Leaf>],
    catalog: &mut Catalog<'_>,
    update: &mut Update,
) -> Result<(), PdfError> {
    let unsupported = || PdfError::Unsupported(STRUCTURE);
    let bookmarks = &document.bookmarks;
    if bookmarks.is_empty() {
        catalog.remove("Outlines");
        return Ok(());
    }
    let known = catalog.root.get_ref("Outlines");
    let known = known.and_then(|id| Some((id.obj_number, u16::try_from(id.gen_number).ok()?)));
    let head = known.unwrap_or_else(|| (update.reserve(), 0));
    let ids: Vec<(u32, u16)> = bookmarks
        .iter()
        .map(|bookmark| bookmark.origin.unwrap_or_else(|| (update.reserve(), 0)))
        .collect();
    let link = |id: (u32, u16)| format!("{} {} R", id.0, id.1);
    let (top, knots) = tie(bookmarks);
    for (index, bookmark) in bookmarks.iter().enumerate() {
        let id = ids[index];
        let before = bookmark.origin.and_then(|_| origin.bookmark(bookmark.id));
        let mut entries = match before {
            Some(_) => {
                let id = ObjectIdentifier::new(id.0, i32::from(id.1));
                let dict = pdf.xref().get::<Dict<'_>>(id).ok_or_else(unsupported)?;
                Entries::parse(dict.data()).ok_or_else(unsupported)?
            }
            None => Entries::default(),
        };
        if before.is_none_or(|before| before.title != bookmark.title) {
            entries.set("Title", text_string(&bookmark.title));
        }
        let is_moved = before.is_none_or(|before| before.target != bookmark.target);
        if let Some(place) = place(bookmark).filter(|place| is_moved || place.is_numbered) {
            entries.remove("A");
            // Страницу могли удалить: такая закладка никуда не ведёт.
            match address(document, place, leaves)? {
                Some(address) => entries.set("Dest", address),
                None => entries.remove("Dest"),
            }
        }
        let knot = &knots[index];
        entries.set("Parent", link(knot.parent.map_or(head, |at| ids[at])));
        for (key, at) in [
            ("Prev", knot.previous),
            ("Next", knot.next),
            ("First", knot.first),
            ("Last", knot.last),
        ] {
            match at {
                Some(at) => entries.set(key, link(ids[at])),
                None => entries.remove(key),
            }
        }
        match (knot.shown, bookmark.is_open) {
            (0, _) => entries.remove("Count"),
            (count, true) => entries.set("Count", count.to_string()),
            (count, false) => entries.set("Count", format!("-{count}")),
        }
        update.replace(id, entries.to_bytes());
    }
    let old = catalog.root.get::<Dict<'_>>("Outlines");
    let old = old.and_then(|dict| Entries::parse(dict.data()));
    let mut entries = old.unwrap_or_default();
    entries.set("Type", "/Outlines");
    for (key, at) in [("First", top.first), ("Last", top.last)] {
        entries.set(key, link(ids[at.ok_or_else(unsupported)?]));
    }
    entries.set("Count", top.shown.to_string());
    update.replace(head, entries.to_bytes());
    catalog.set("Outlines", link(head));
    Ok(())
}

/// Связи по уровням. Первым возвращается корень списка.
fn tie(bookmarks: &[Bookmark]) -> (Knot, Vec<Knot>) {
    let mut top = Knot::default();
    let mut knots = vec![Knot::default(); bookmarks.len()];
    // Закладки, внутри которых стоит текущая.
    let mut path: Vec<usize> = Vec::new();
    for (index, bookmark) in bookmarks.iter().enumerate() {
        path.truncate(bookmark.level);
        let parent = path.last().copied();
        let outer = match parent {
            Some(parent) => &mut knots[parent],
            None => &mut top,
        };
        let previous = outer.last.replace(index);
        outer.first.get_or_insert(index);
        if let Some(previous) = previous {
            knots[previous].next = Some(index);
        }
        (knots[index].parent, knots[index].previous) = (parent, previous);
        path.push(index);
    }
    for index in (0..bookmarks.len()).rev() {
        let inner = if bookmarks[index].is_open {
            knots[index].shown
        } else {
            0
        };
        let outer = match knots[index].parent {
            Some(parent) => &mut knots[parent],
            None => &mut top,
        };
        outer.shown += 1 + inner;
    }
    (top, knots)
}

/// Место в координатах файла. `None` — страницы больше нет.
pub(super) fn address(
    document: &Document,
    place: &Destination,
    leaves: &[Option<Leaf>],
) -> Result<Option<String>, PdfError> {
    let Some((index, point)) = document.locate(place) else {
        return Ok(None);
    };
    let leaf = leaves.get(index).and_then(Option::as_ref);
    let leaf = leaf.ok_or(PdfError::Unsupported(STRUCTURE))?;
    let (number, generation) = leaf.id;
    Ok(Some(match point {
        Some(point) => {
            let point = Point::new(f64::from(point.x), f64::from(point.y));
            let point = leaf.to_page.inverse() * point;
            let (x, y) = (point.x, point.y);
            format!("[{number} {generation} R /XYZ {x:.2} {y:.2} null]")
        }
        None => format!("[{number} {generation} R /Fit]"),
    }))
}
