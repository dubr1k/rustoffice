//! Гиперссылки XLSX для CLI и MCP.

use ro_calc::{CellKey, Range, SheetId};
use ro_i18n::{Language, Phrase};
use ro_sheets::{Hyperlink, Workbook};
use serde_json::{Value, json};

use super::message;
use super::sheets::{resolve, whole};
use crate::scratch::Scratch;
use crate::{Change, CommandError};

fn text(link: &Hyperlink) -> String {
    match link.tip.is_empty() {
        true => link.target.to_string(),
        false => format!("{} ({})", link.target, link.tip),
    }
}

/// Ссылки области, как их видит агент до и после правки.
fn summary(book: &Workbook, sheet: SheetId, range: Range) -> String {
    let links = book.links(sheet).iter();
    let known = links.filter(|link| link.range.intersection(&range).is_some());
    let mut known: Vec<String> = known.map(text).collect();
    known.dedup();
    known.join("; ")
}

pub(super) fn set(
    scratch: &mut Scratch<Workbook>,
    at: &str,
    (find, url, tip): (Option<&str>, Option<&str>, Option<&str>),
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    if find.is_some() {
        return Err(CommandError::invalid(&Phrase::new(
            "в книге ссылка занимает ячейку целиком, find не нужен",
            "in a workbook a link takes the whole cell, find is not used",
        )));
    }
    let book = scratch.model();
    let (sheet, range) = resolve(book, at)?;
    let key = CellKey::new(sheet, range.start);
    let before = (summary(book, sheet, range), book.shown(key, language).text);
    let place = whole(sheet, range);
    let edit = match url {
        Some(url) => {
            // Без tip подсказка прежней ссылки остаётся.
            let known = book.link_at(key).map_or("", |link| link.tip.as_str());
            book.set_link(&place, url, tip.unwrap_or(known))
        }
        None => book.remove_link(&place),
    };
    scratch.commit(edit.map_err(|error| message(&error))?)?;
    let book = scratch.model();
    let mut changes = vec![Change {
        at: at.to_owned(),
        before: before.0,
        after: summary(book, sheet, range),
        ..Change::default()
    }];
    let shown = book.shown(key, language).text;
    if shown != before.1 {
        changes.push(Change {
            at: book.address(key),
            before: before.1,
            after: shown,
            ..Change::default()
        });
    }
    Ok(changes)
}

/// Ссылка ячейки.
pub(super) fn describe(book: &Workbook, key: CellKey) -> Option<Value> {
    let link = book.link_at(key)?;
    let mut item = json!({ "url": link.target.to_string() });
    if !link.tip.is_empty() {
        item["tip"] = link.tip.as_str().into();
    }
    Some(item)
}
