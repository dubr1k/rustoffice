//! Закладки и ссылки страниц. Адрес закладки — `b3`, ссылки — `2/l1`.

use ro_pdf::{
    Bookmark, BookmarkId, Destination, Document, Link, LinkTarget, PdfTransaction, Point,
};

use super::{message, page_index, sides};
use crate::edit::BookmarkMove;
use crate::scratch::Scratch;
use crate::{Change, CommandError, Item};

type Changes = Result<Vec<Change>, CommandError>;

/// `None` — это адрес не закладки.
pub(super) fn id(document: &Document, at: &str) -> Option<Result<BookmarkId, CommandError>> {
    let number = at.strip_prefix('b')?.parse().ok()?;
    let known = document.bookmark(BookmarkId(number)).map(|known| known.id);
    Some(known.ok_or_else(|| CommandError::unknown_address(at)))
}

fn find(document: &Document, at: &str) -> Result<BookmarkId, CommandError> {
    id(document, at).unwrap_or_else(|| Err(CommandError::unknown_address(at)))
}

/// Поля перехода: страница и высота на ней или адрес.
fn aim(document: &Document, item: Item, target: Option<&LinkTarget>) -> Item {
    let place = |place: &Destination| document.locate(place);
    match target {
        Some(LinkTarget::Place(known)) => {
            let found = place(known);
            let y = found.and_then(|(_, point)| point);
            item.maybe("to_page", found.map(|(page, _)| page + 1))
                .maybe(
                    "y",
                    y.map(|point| (f64::from(point.y) * 100.0).round() / 100.0),
                )
        }
        Some(LinkTarget::Web(address)) => item.with("url", address.clone()),
        Some(LinkTarget::Blocked) => item.with("is_blocked", true),
        None => item,
    }
}

pub(super) fn describe(document: &Document, bookmark: &Bookmark) -> Item {
    let item = Item::new(bookmark.id.to_string(), "bookmark", bookmark.title.clone());
    let item = item.with("level", bookmark.level);
    aim(document, item, bookmark.target.as_ref())
}

pub(super) fn describe_link(document: &Document, page: usize, index: usize, link: &Link) -> Item {
    let at = format!("{}/l{}", page + 1, index + 1);
    // Текст под ссылкой: по нему её узнаёт человек.
    let text = document.pages.get(page).map(|page| {
        let parts = page.text.iter();
        let under = parts.filter(|part| part.rect.intersects(&link.rect));
        let under: Vec<&str> = under.map(|part| part.text.trim()).collect();
        under.join(" ")
    });
    // Сам текст уже есть в строках страницы, поиск не должен найти его дважды.
    let text = text.filter(|text| !text.is_empty());
    let item = Item::new(at, "link", String::new()).maybe("label", text);
    let item = item.with("page", page + 1).with("rect", sides(&link.rect));
    aim(document, item, link.target.as_ref())
}

/// Страница и точка из запроса.
fn place(
    document: &Document,
    page: usize,
    y: Option<f32>,
) -> Result<(usize, Option<Point>), CommandError> {
    let point = y.map(|y| Point { x: 0.0, y });
    Ok((page_index(document, page)?, point))
}

fn commit(
    scratch: &mut Scratch<Document>,
    edit: Result<PdfTransaction, ro_pdf::EditError>,
) -> Result<(), CommandError> {
    scratch.commit(edit.map_err(|e| message(&e))?)?;
    Ok(())
}

fn title(document: &Document, id: BookmarkId) -> String {
    let known = document.bookmark(id);
    known.map(|known| known.title.clone()).unwrap_or_default()
}

/// Куда ведёт закладка, для описания изменения.
fn page_of(document: &Document, id: BookmarkId) -> String {
    let known = document
        .bookmark(id)
        .and_then(|known| known.target.as_ref());
    match known {
        Some(LinkTarget::Place(place)) => {
            let found = document.locate(place);
            found.map_or_else(String::new, |(page, _)| (page + 1).to_string())
        }
        Some(LinkTarget::Web(address)) => address.clone(),
        _ => String::new(),
    }
}

pub(super) fn add(
    scratch: &mut Scratch<Document>,
    text: &str,
    (page, y): (usize, Option<f32>),
    after: Option<&str>,
    parent: Option<&str>,
) -> Changes {
    let model = scratch.model();
    let after = after.map(|at| find(model, at)).transpose()?;
    let parent = parent.map(|at| find(model, at)).transpose()?;
    let id = model.next_bookmark();
    let edit = model.add_bookmark(text, place(model, page, y)?, after, parent);
    commit(scratch, edit)?;
    Ok(vec![Change {
        at: id.to_string(),
        after: title(scratch.model(), id),
        ..Change::default()
    }])
}

pub(super) fn rename(scratch: &mut Scratch<Document>, id: BookmarkId, text: &str) -> Changes {
    let before = title(scratch.model(), id);
    let edit = scratch.model().rename_bookmark(id, text);
    commit(scratch, edit)?;
    Ok(vec![Change {
        at: id.to_string(),
        before,
        after: title(scratch.model(), id),
        ..Change::default()
    }])
}

pub(super) fn retarget(
    scratch: &mut Scratch<Document>,
    at: &str,
    page: usize,
    y: Option<f32>,
) -> Changes {
    let model = scratch.model();
    let id = find(model, at)?;
    let (page, point) = place(model, page, y)?;
    let before = page_of(model, id);
    let edit = model.aim_bookmark(id, page, point);
    commit(scratch, edit)?;
    Ok(vec![Change {
        at: at.to_owned(),
        before,
        after: page_of(scratch.model(), id),
        ..Change::default()
    }])
}

pub(super) fn shift(scratch: &mut Scratch<Document>, at: &str, to: BookmarkMove) -> Changes {
    let id = find(scratch.model(), at)?;
    // Номер в списке и уровень: видно и перестановку, и вложение.
    let spot = |document: &Document| {
        let mut known = document.bookmarks.iter().enumerate();
        let found = known.find(|(_, known)| known.id == id);
        found.map_or_else(String::new, |(index, known)| {
            format!("{} · {}", index + 1, known.level)
        })
    };
    let before = spot(scratch.model());
    let edit = scratch.model().step_bookmark(id, to.into());
    commit(scratch, edit)?;
    Ok(vec![Change {
        at: at.to_owned(),
        before,
        after: spot(scratch.model()),
        ..Change::default()
    }])
}

/// Удаляет закладку вместе с вложенными и называет каждую.
pub(super) fn remove(scratch: &mut Scratch<Document>, id: BookmarkId) -> Changes {
    let before = scratch.model().bookmarks.clone();
    let edit = scratch.model().remove_bookmark(id);
    commit(scratch, edit)?;
    let model = scratch.model();
    let gone = before
        .iter()
        .filter(|known| model.bookmark(known.id).is_none());
    Ok(gone
        .map(|known| Change {
            at: known.id.to_string(),
            before: known.title.clone(),
            ..Change::default()
        })
        .collect())
}
