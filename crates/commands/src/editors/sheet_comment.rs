//! Примечания XLSX для CLI и MCP. Адрес — `Итоги!B2/c1`: просто `c1` в книге
//! называет ячейку.

use ro_calc::{CellKey, Range, SheetId};
use ro_i18n::{Language, Phrase};
use ro_sheets::{CommentEdit, CommentId, Selection, SheetComment, Workbook};
use serde_json::Value;

use super::sheets::{resolve, whole};
use super::{comments as shared, message};
use crate::scratch::Scratch;
use crate::{Change, CommandError, Edit, Item};

fn split(at: &str) -> Option<(&str, CommentId)> {
    // В имени листа Excel косой черты не бывает.
    let (cell, id) = at.trim().rsplit_once('/')?;
    Some((cell, CommentId::parse(id)?))
}

/// Ячейка, о которой говорит адрес примечания. Другой адрес не меняется.
pub(super) fn cell(at: &str) -> &str {
    split(at).map_or(at, |(cell, _)| cell)
}

pub(super) fn is_address(at: &str) -> bool {
    split(at).is_some()
}

fn prefix(book: &Workbook, sheet: SheetId, comment: &SheetComment) -> String {
    format!("{}/", book.address(CellKey::new(sheet, comment.cell)))
}

/// Примечание стоит именно в названной ячейке.
fn find(book: &Workbook, at: &str) -> Result<CommentId, CommandError> {
    let unknown = || CommandError::unknown_address(at);
    let (cell, id) = split(at).ok_or_else(unknown)?;
    let (home, range) = resolve(book, cell)?;
    let (sheet, comment) = book.comment(id).ok_or_else(unknown)?;
    let is_here = sheet == home && range == Range::new(comment.cell, comment.cell);
    is_here.then_some(id).ok_or_else(unknown)
}

/// Обсуждение внутри ответа о ячейке.
pub(super) fn value(book: &Workbook, key: CellKey) -> Option<Value> {
    let comment = book.comment_at(key)?;
    let prefix = prefix(book, key.sheet, comment);
    Some(shared::value(&prefix, &comment.thread).into())
}

pub(super) fn describe(book: &Workbook, at: &str) -> Result<Item, CommandError> {
    let id = find(book, at)?;
    let found = book.comment(id);
    let item = found.and_then(|(sheet, comment)| {
        let thread = &comment.thread;
        let prefix = prefix(book, sheet, comment);
        Some(shared::describe(&prefix, thread, thread.find(id)?))
    });
    item.ok_or_else(|| CommandError::unknown_address(at))
}

/// Обсуждения книги для её оглавления.
pub(super) fn outline(book: &Workbook) -> Vec<Item> {
    let layouts = book.layouts.iter();
    let all = layouts.flat_map(|layout| {
        let comments = layout.comments.iter();
        comments.map(|comment| {
            let prefix = prefix(book, layout.id, comment);
            shared::describe(&prefix, &comment.thread, &comment.thread.remark)
        })
    });
    all.collect()
}

pub(super) fn add(
    scratch: &mut Scratch<Workbook>,
    at: &str,
    find: Option<&str>,
    text: &str,
    author: Option<&String>,
) -> Result<Vec<Change>, CommandError> {
    let book = scratch.model();
    let (sheet, range) = resolve(book, at)?;
    let merged = book.layout(sheet).and_then(|l| l.merged_at(range.start));
    if find.is_some() || !(range.is_single() || merged == Some(range)) {
        return Err(CommandError::invalid(&Phrase::new(
            "примечание относится к одной ячейке, укажите её в at без find",
            "a comment belongs to one cell, name it in at without find",
        )));
    }
    let edit = CommentEdit::Add {
        signature: shared::sign(author),
        text: text.to_owned(),
    };
    let edit = book.edit_comments(&whole(sheet, range), &edit);
    scratch.commit(edit.map_err(|error| message(&error))?)?;
    Ok(newest(scratch.model()))
}

/// Правит начатое обсуждение: отвечает, отмечает решённым, меняет текст или
/// удаляет.
pub(super) fn change(
    scratch: &mut Scratch<Workbook>,
    at: &str,
    edit: &Edit,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    let book = scratch.model();
    let id = find(book, at)?;
    let Some(change) = shared::thread_edit(edit, id) else {
        return Err(CommandError::unknown_address(at));
    };
    let show = |book: &Workbook| {
        let thread = book.comment(id).map(|(_, comment)| &comment.thread);
        match edit {
            Edit::ResolveComment { .. } => {
                super::on_off(thread.is_some_and(|thread| thread.is_resolved), language)
            }
            _ => thread
                .and_then(|thread| thread.find(id))
                .map(|remark| remark.text.clone())
                .unwrap_or_default(),
        }
    };
    let before = show(book);
    let done = book.edit_comments(&Selection::default(), &CommentEdit::Thread(change));
    scratch.commit(done.map_err(|error| message(&error))?)?;
    if matches!(edit, Edit::ReplyComment { .. }) {
        return Ok(newest(scratch.model()));
    }
    let after = match edit {
        Edit::Delete { .. } => language.pick("удалено", "deleted").to_owned(),
        _ => show(scratch.model()),
    };
    Ok(vec![Change {
        at: at.to_owned(),
        before,
        after,
        ..Change::default()
    }])
}

/// Новое высказывание с его адресом.
fn newest(book: &Workbook) -> Vec<Change> {
    let remark = shared::newest(book.threads());
    let change = remark.and_then(|remark| {
        let (sheet, comment) = book.comment(remark.id)?;
        Some(Change {
            at: format!("{}{}", prefix(book, sheet, comment), remark.id),
            after: remark.text.clone(),
            ..Change::default()
        })
    });
    change.into_iter().collect()
}
