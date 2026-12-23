//! Рисунки XLSX для CLI и MCP. Адрес — `Итоги/i1`.

use ro_calc::{CellKey, SheetId};
use ro_i18n::{Language, Phrase};
use ro_sheets::{ChartAnchor, PictureEdit, PictureId, SheetPicture, Workbook};

use super::message;
use super::sheets::resolve;
use crate::scratch::Scratch;
use crate::{Change, CommandError, Edit, Item};

fn split(at: &str) -> Option<(&str, PictureId)> {
    // В имени листа Excel косой черты не бывает.
    let (sheet, id) = at.trim().rsplit_once('/')?;
    Some((sheet, PictureId(id.strip_prefix('i')?.parse().ok()?)))
}

pub(super) fn is_address(at: &str) -> bool {
    split(at).is_some()
}

fn address(book: &Workbook, sheet: SheetId, id: PictureId) -> String {
    let name = book.book.sheet(sheet).map_or("", |own| own.name.as_str());
    format!("{}/i{}", ro_calc::syntax::quote_sheet(name), id.0)
}

fn find<'a>(book: &'a Workbook, at: &str) -> Result<(SheetId, &'a SheetPicture), CommandError> {
    let unknown = || CommandError::unknown_address(at);
    let (home, id) = split(at).ok_or_else(unknown)?;
    let (sheet, own) = book.picture(id).ok_or_else(unknown)?;
    let is_here = resolve(book, home)?.0 == sheet;
    is_here.then_some((sheet, own)).ok_or_else(unknown)
}

fn item(book: &Workbook, sheet: SheetId, own: &SheetPicture) -> Item {
    let text = own.description.clone();
    let item = Item::new(address(book, sheet, own.id), "picture", text)
        .with("name", own.name.clone())
        .with("cell", book.address(CellKey::new(sheet, own.cell())));
    match &own.anchor {
        ChartAnchor::Cells { to, .. } => {
            item.with("to", book.address(CellKey::new(sheet, to.cell)))
        }
        ChartAnchor::Sized { width, height, .. } => {
            item.with("width", *width).with("height", *height)
        }
    }
}

pub(super) fn describe(book: &Workbook, at: &str) -> Result<Item, CommandError> {
    let (sheet, own) = find(book, at)?;
    Ok(item(book, sheet, own))
}

/// Рисунки книги для её оглавления.
pub(super) fn outline(book: &Workbook) -> Vec<Item> {
    let layouts = book.layouts.iter();
    let all = layouts.flat_map(|layout| {
        let pictures = layout.pictures.iter();
        pictures.map(|own| item(book, layout.id, own))
    });
    all.collect()
}

/// Рисунок и место, куда его переносят, внутри разрешённой области.
pub(super) fn covers(book: &Workbook, scope: &str, at: &str, to: Option<&str>) -> bool {
    let (Ok((home, scope)), Ok((sheet, own))) = (resolve(book, scope), find(book, at)) else {
        return false;
    };
    let is_target = to.is_none_or(|to| {
        let to = target(book, sheet, to);
        to.is_ok_and(|to| scope.contains(to))
    });
    let far = match &own.anchor {
        ChartAnchor::Cells { to, .. } => to.cell,
        ChartAnchor::Sized { from, .. } => from.cell,
    };
    home == sheet && scope.contains(own.cell()) && scope.contains(far) && is_target
}

/// Ячейка того же листа: `B5` или полный адрес.
fn target(book: &Workbook, sheet: SheetId, to: &str) -> Result<ro_calc::Cell, CommandError> {
    let found = book.parse_range(to, sheet);
    let found = found.filter(|(home, range)| *home == sheet && range.is_single());
    let found = found.map(|(_, range)| range.start);
    found.ok_or_else(|| CommandError::unknown_address(to))
}

fn summary(own: &SheetPicture) -> String {
    let cell = own.cell();
    let place = match &own.anchor {
        ChartAnchor::Cells { to, .. } => format!("{cell}:{}", to.cell),
        ChartAnchor::Sized { width, height, .. } => format!("{cell}, {width} × {height}"),
    };
    match own.description.is_empty() {
        true => place,
        false => format!("{place}, {}", own.description),
    }
}

pub(super) fn insert(
    scratch: &mut Scratch<Workbook>,
    at: &str,
    picture: Option<&ro_pdf::Picture>,
    text: &str,
) -> Result<Vec<Change>, CommandError> {
    let book = scratch.model();
    let (sheet, range) = resolve(book, at)?;
    let picture = picture.ok_or_else(|| {
        CommandError::invalid(&Phrase::new(
            "изображение не прочитано",
            "the image was not read",
        ))
    })?;
    let edit = book.insert_picture(
        CellKey::new(sheet, range.start),
        picture.data.clone(),
        (picture.width, picture.height),
        picture.orientation,
        text,
    );
    scratch.commit(edit.map_err(|error| message(&error))?)?;
    let book = scratch.model();
    let own = book.pictures(sheet).last();
    let change = own.map(|own| Change {
        at: address(book, sheet, own.id),
        after: summary(own),
        ..Change::default()
    });
    Ok(change.into_iter().collect())
}

/// Переносит, меняет размер и описание или удаляет.
pub(super) fn change(
    scratch: &mut Scratch<Workbook>,
    at: &str,
    edit: &Edit,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    let (sheet, own) = find(scratch.model(), at)?;
    let (id, before) = (own.id, summary(own));
    let mut edits = Vec::new();
    match edit {
        Edit::Delete { .. } => edits.push(PictureEdit::Remove),
        Edit::SetPicture {
            to,
            width,
            height,
            text,
            ..
        } => {
            match (width, height) {
                (Some(width), Some(height)) => edits.push(PictureEdit::Size(*width, *height)),
                (None, None) => {}
                _ => {
                    return Err(CommandError::invalid(&Phrase::new(
                        "укажите width и height вместе",
                        "set width and height together",
                    )));
                }
            }
            if let Some(to) = to {
                let cell = target(scratch.model(), sheet, to)?;
                edits.push(PictureEdit::Move(cell));
            }
            edits.extend(text.clone().map(PictureEdit::Describe));
        }
        _ => return Err(CommandError::unknown_address(at)),
    }
    for edit in &edits {
        let done = scratch.model().edit_picture(id, edit);
        scratch.commit(done.map_err(|error| message(&error))?)?;
    }
    let after = match scratch.model().picture(id) {
        Some((_, own)) => summary(own),
        None => language.pick("удалено", "deleted").to_owned(),
    };
    Ok(vec![Change {
        at: at.to_owned(),
        before,
        after,
        ..Change::default()
    }])
}
