//! Изменение ссылок PDF. Номера в адресе 2/l1 начинаются с единицы.

use ro_i18n::Phrase;
use ro_pdf::{Document, Link, LinkAddress, LinkEdit, LinkTarget, Rect};

use super::{message, page_index, sides};
use crate::scratch::Scratch;
use crate::{Change, CommandError};

pub(super) fn find(model: &Document, at: &str) -> Option<(usize, usize)> {
    let (page, index) = at.split_once("/l")?;
    let page = page_index(model, page.parse().ok()?).ok()?;
    let index = index.parse::<usize>().ok()?.checked_sub(1)?;
    model.pages[page].links.get(index)?;
    Some((page, index))
}

fn destination(model: &Document, link: &Link) -> String {
    match &link.target {
        Some(LinkTarget::Place(place)) => model
            .locate(place)
            .map(|(page, _)| (page + 1).to_string())
            .unwrap_or_default(),
        Some(LinkTarget::Web(url)) => url.clone(),
        _ => String::new(),
    }
}

fn target(
    model: &Document,
    url: Option<&str>,
    to_page: Option<usize>,
) -> Result<LinkAddress, CommandError> {
    match (url, to_page) {
        (Some(url), None) => Ok(LinkAddress::Web(url.to_owned())),
        (None, Some(page)) => Ok(LinkAddress::Page(page_index(model, page)?)),
        _ => Err(CommandError::invalid(&Phrase::new(
            "укажите ровно одно поле для ссылки, url или to_page",
            "provide exactly one link target, url or to_page",
        ))),
    }
}

type Changes = Result<Vec<Change>, CommandError>;

pub(super) fn add(
    scratch: &mut Scratch<Document>,
    page: usize,
    rect: Rect,
    url: Option<&str>,
    to_page: Option<usize>,
) -> Changes {
    let model = scratch.model();
    let page = page_index(model, page)?;
    let to = target(model, url, to_page)?;
    let index = model.pages[page].links.len();
    commit(scratch, page, index, LinkEdit::Add { rect, to })
}

pub(super) fn change(
    scratch: &mut Scratch<Document>,
    at: &str,
    rect: Option<Rect>,
    url: Option<&str>,
    to_page: Option<usize>,
) -> Changes {
    let model = scratch.model();
    let (page, index) = find(model, at).ok_or_else(|| CommandError::unknown_address(at))?;
    let to = (url.is_some() || to_page.is_some())
        .then(|| target(model, url, to_page))
        .transpose()?;
    commit(scratch, page, index, LinkEdit::Set { index, rect, to })
}

pub(super) fn remove(scratch: &mut Scratch<Document>, at: &str) -> Changes {
    let (page, index) =
        find(scratch.model(), at).ok_or_else(|| CommandError::unknown_address(at))?;
    commit(scratch, page, index, LinkEdit::Remove(index))
}

fn commit(scratch: &mut Scratch<Document>, page: usize, index: usize, edit: LinkEdit) -> Changes {
    let model = scratch.model();
    let old = model.pages[page].links.get(index);
    let before = old.map(|link| destination(model, link)).unwrap_or_default();
    let previous = old.map(|link| sides(&link.rect));
    let removed = matches!(edit, LinkEdit::Remove(_));
    let transaction = model
        .edit_link(page, edit)
        .map_err(|error| message(&error))?;
    scratch.commit(transaction)?;
    let model = scratch.model();
    let new = model.pages[page].links.get(index).filter(|_| !removed);
    Ok(vec![Change {
        at: format!("{}/l{}", page + 1, index + 1),
        before,
        after: new.map(|link| destination(model, link)).unwrap_or_default(),
        rect: new.map(|link| sides(&link.rect)).or(previous),
        ..Change::default()
    }])
}
