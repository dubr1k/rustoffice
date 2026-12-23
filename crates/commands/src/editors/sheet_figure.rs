//! Фигуры и надписи XLSX для CLI и MCP. Адрес — `Итоги/shape1`.

use ro_calc::{Cell, CellKey, Range, SheetId};
use ro_i18n::{Language, Phrase};
use ro_sheets::figures::FigureChange;
use ro_sheets::{ChartAnchor, FigureEdit, FigureId, SheetFigure, Workbook};

use super::look::{effects, effects_value};
use super::message;
use super::sheets::resolve;
use crate::figure::{ShapeFields, art_name};
use crate::scratch::Scratch;
use crate::{Change, CommandError, Edit, Item};

/// Кегль новой фигуры: обычный размер текста Excel.
const SIZE: u32 = 1100;

fn split(at: &str) -> Option<(&str, FigureId)> {
    // В имени листа Excel косой черты не бывает.
    let (sheet, id) = at.trim().rsplit_once('/')?;
    Some((sheet, FigureId(id.strip_prefix("shape")?.parse().ok()?)))
}

pub(super) fn is_address(at: &str) -> bool {
    split(at).is_some()
}

fn address(book: &Workbook, sheet: SheetId, id: FigureId) -> String {
    let name = book.book.sheet(sheet).map_or("", |own| own.name.as_str());
    format!("{}/shape{}", ro_calc::syntax::quote_sheet(name), id.0)
}

fn find<'a>(book: &'a Workbook, at: &str) -> Result<(SheetId, &'a SheetFigure), CommandError> {
    let unknown = || CommandError::unknown_address(at);
    let (home, id) = split(at).ok_or_else(unknown)?;
    let (sheet, own) = book.figure(id).ok_or_else(unknown)?;
    let is_here = resolve(book, home)?.0 == sheet;
    is_here.then_some((sheet, own)).ok_or_else(unknown)
}

fn kind(own: &SheetFigure) -> &str {
    art_name(&own.art)
}

fn item(book: &Workbook, sheet: SheetId, own: &SheetFigure) -> Item {
    let description = Some(own.description.clone()).filter(|text| !text.is_empty());
    let look = own.art.figure().map(|figure| &figure.look);
    let item = Item::new(address(book, sheet, own.id), "shape", own.art.text())
        .with("name", own.name.clone())
        .with("shape", kind(own))
        .maybe("description", description)
        .maybe("effects", look.and_then(effects_value))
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

/// Фигуры книги для её оглавления.
pub(super) fn outline(book: &Workbook) -> Vec<Item> {
    let layouts = book.layouts.iter();
    let all = layouts.flat_map(|layout| {
        let figures = layout.figures.iter();
        figures.map(|own| item(book, layout.id, own))
    });
    all.collect()
}

/// Ячейка того же листа: `B5` или полный адрес.
fn target(book: &Workbook, sheet: SheetId, to: &str) -> Result<Cell, CommandError> {
    let found = book.parse_range(to, sheet);
    let found = found.filter(|(home, range)| *home == sheet && range.is_single());
    let found = found.map(|(_, range)| range.start);
    found.ok_or_else(|| CommandError::unknown_address(to))
}

/// Фигура и её новое место внутри разрешённой области.
pub(super) fn covers(book: &Workbook, scope: &str, edit: &Edit) -> bool {
    let Ok((home, area)) = resolve(book, scope) else {
        return false;
    };
    let is_inside = |(sheet, range): (SheetId, Range)| {
        sheet == home && area.contains(range.start) && area.contains(range.end)
    };
    let is_known = |at: &str| {
        find(book, at).is_ok_and(|(sheet, own)| {
            let far = match &own.anchor {
                ChartAnchor::Cells { to, .. } => to.cell,
                ChartAnchor::Sized { from, .. } => from.cell,
            };
            is_inside((sheet, Range::new(own.cell(), far)))
        })
    };
    match edit {
        Edit::Delete { at } => is_known(at),
        Edit::SetShapeEffects(wanted) => is_known(&wanted.at),
        Edit::InsertShape(fields) => resolve(book, &fields.at).is_ok_and(is_inside),
        Edit::SetShape(fields) => {
            let is_target = fields.to.as_deref().is_none_or(|to| {
                let to = target(book, home, to);
                to.is_ok_and(|to| area.contains(to))
            });
            is_known(&fields.at) && is_target
        }
        _ => false,
    }
}

fn summary(own: &SheetFigure) -> String {
    let cell = own.cell();
    let place = match &own.anchor {
        ChartAnchor::Cells { to, .. } => format!("{cell}:{}", to.cell),
        ChartAnchor::Sized { width, height, .. } => format!("{cell}, {width} × {height}"),
    };
    let text = own.art.text();
    match text.is_empty() {
        true => format!("{}, {place}", kind(own)),
        false => format!("{}, {place}, {text}", kind(own)),
    }
}

pub(super) fn insert(
    scratch: &mut Scratch<Workbook>,
    fields: &ShapeFields,
) -> Result<Vec<Change>, CommandError> {
    fields.check_sheet()?;
    let book = scratch.model();
    let (sheet, range) = resolve(book, &fields.at)?;
    let cell = match &fields.to {
        Some(to) => target(book, sheet, to)?,
        None => range.start,
    };
    let art = fields.art(SIZE)?.changed(&fields.look()?);
    let art = art.map_err(|error| CommandError::invalid(&error))?;
    let key = CellKey::new(sheet, cell);
    let done = book.insert_figure(key, art, fields.dimensions()?);
    scratch.commit(done.map_err(|error| message(&error))?)?;
    let id = scratch.model().figures(sheet).last().map(|own| own.id);
    if let (Some(id), Some(text)) = (id, &fields.description) {
        let edit = FigureEdit::Describe(text.clone());
        let done = scratch.model().edit_figure(id, &edit);
        scratch.commit(done.map_err(|error| message(&error))?)?;
    }
    let book = scratch.model();
    let change = book.figures(sheet).last().map(|own| Change {
        at: address(book, sheet, own.id),
        after: summary(own),
        ..Change::default()
    });
    Ok(change.into_iter().collect())
}

/// Меняет вид, текст и место или удаляет.
pub(super) fn change(
    scratch: &mut Scratch<Workbook>,
    edit: &Edit,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    let at = match edit {
        Edit::Delete { at } => at,
        Edit::SetShape(fields) => &fields.at,
        Edit::SetShapeEffects(wanted) => &wanted.at,
        _ => return Err(CommandError::unknown_address("")),
    };
    let book = scratch.model();
    let (sheet, own) = find(book, at)?;
    let (id, before) = (own.id, summary(own));
    let mut edits = Vec::new();
    match edit {
        Edit::SetShape(fields) => {
            fields.check_sheet()?;
            let look = fields.change()?;
            if look != FigureChange::default() {
                edits.push(FigureEdit::Change(Box::new(look)));
            }
            if let Some((width, height)) = fields.dimensions()? {
                edits.push(FigureEdit::Size(width, height));
            }
            if let Some(to) = &fields.to {
                edits.push(FigureEdit::Move(target(book, sheet, to)?));
            }
            edits.extend(fields.description.clone().map(FigureEdit::Describe));
        }
        Edit::SetShapeEffects(wanted) => {
            edits.push(FigureEdit::Change(Box::new(FigureChange {
                looks: effects(wanted)?,
                ..FigureChange::default()
            })));
        }
        _ => edits.push(FigureEdit::Remove),
    }
    if edits.is_empty() {
        return Err(CommandError::invalid(&Phrase::new(
            "не указано, что изменить",
            "nothing to change is given",
        )));
    }
    for edit in &edits {
        let done = scratch.model().edit_figure(id, edit);
        scratch.commit(done.map_err(|error| message(&error))?)?;
    }
    let after = match scratch.model().figure(id) {
        Some((_, own)) => summary(own),
        None => language.pick("удалено", "deleted").to_owned(),
    };
    Ok(vec![Change {
        at: at.clone(),
        before,
        after,
        ..Change::default()
    }])
}
