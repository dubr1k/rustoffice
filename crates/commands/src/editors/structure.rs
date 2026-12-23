//! Строки, столбцы и имена листов XLSX.

use std::collections::BTreeMap;

use ro_calc::syntax::{StructureEdit, quote_sheet};
use ro_calc::{Cell, CellKey, MAX_COLUMNS, MAX_ROWS, SheetId, column_name};
use ro_i18n::{Language, Phrase, tr};
use ro_sheets::{LockScope, Operation, SheetsTransaction, Workbook};

use super::message;
use crate::scratch::Scratch;
use crate::{Change, CommandError, Edit, ErrorCode};

/// Сколько знаков удалённого содержимого показывать в перечне изменений.
const MAX_CONTENT: usize = 400;
/// Сколько строк меняют высоту за одну операцию.
const MAX_RESIZED: u32 = 10_000;

/// Вставка и удаление. Адрес называет строки или столбцы: `Лист!3:4`,
/// `Лист!B:C` или любой диапазон в них.
pub(super) fn restructure(
    scratch: &mut Scratch<Workbook>,
    edit: &Edit,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    let (at, is_rows, is_insertion) = match edit {
        Edit::InsertRows { at } => (at, true, true),
        Edit::DeleteRows { at } => (at, true, false),
        Edit::InsertColumns { at } => (at, false, true),
        Edit::DeleteColumns { at } => (at, false, false),
        _ => return Ok(Vec::new()),
    };
    let book = scratch.model();
    let numbers_needed = || {
        CommandError::invalid(&match is_rows {
            true => Phrase::new(
                "нужны номера строк, например «Итоги!3:4»",
                "row numbers are needed, for example \"Totals!3:4\"",
            ),
            false => Phrase::new(
                "нужны буквы столбцов, например «Итоги!B:C»",
                "column letters are needed, for example \"Totals!B:C\"",
            ),
        })
    };
    let found = book.first_sheet();
    let found = found.and_then(|first| book.parse_range(at, first));
    let Some((sheet, range)) = found else {
        // Имя листа или диапазона существует, но строк не называет.
        super::sheets::resolve(book, at)?;
        return Err(numbers_needed());
    };
    check(book, sheet, LockScope::Cells)?;
    let (first, count, limit) = match is_rows {
        true => (range.start.row, range.rows(), MAX_ROWS),
        false => (range.start.column, range.columns(), MAX_COLUMNS),
    };
    // `B:C` называет все строки листа: скорее всего, операция перепутана.
    if count == limit {
        return Err(numbers_needed());
    }
    let change = match (is_rows, is_insertion) {
        (true, true) => StructureEdit::InsertRows { at: first, count },
        (true, false) => StructureEdit::DeleteRows { at: first, count },
        (false, true) => StructureEdit::InsertColumns { at: first, count },
        (false, false) => StructureEdit::DeleteColumns { at: first, count },
    };
    let name = book.book.sheet(sheet).map_or("", |sheet| &sheet.name);
    let last = first + count - 1;
    let place = match is_rows {
        true => format!("{}!{}:{}", quote_sheet(name), first + 1, last + 1),
        false => format!(
            "{}!{}:{}",
            quote_sheet(name),
            column_name(first),
            column_name(last)
        ),
    };
    let before = match is_insertion {
        true => String::new(),
        false => content(book, sheet, &|cell| change.cell(cell).is_none(), language),
    };
    let transaction = book.edit_structure(sheet, change);
    scratch.commit(transaction.map_err(|error| message(&error))?)?;
    let after = match (is_rows, is_insertion) {
        (true, true) => tr!(
            language,
            "вставлено строк: {count}",
            "rows inserted: {count}"
        ),
        (true, false) => tr!(language, "удалено строк: {count}", "rows deleted: {count}"),
        (false, true) => tr!(
            language,
            "вставлено столбцов: {count}",
            "columns inserted: {count}"
        ),
        (false, false) => tr!(
            language,
            "удалено столбцов: {count}",
            "columns deleted: {count}"
        ),
    };
    Ok(vec![Change {
        at: place,
        before,
        after,
        ..Change::default()
    }])
}

pub(super) fn rename(
    scratch: &mut Scratch<Workbook>,
    at: &str,
    name: &str,
) -> Result<Vec<Change>, CommandError> {
    let book = scratch.model();
    let (sheet, _) = super::sheets::resolve(book, at)?;
    check(book, sheet, LockScope::Names)?;
    let title = |book: &Workbook| {
        let sheet = book.book.sheet(sheet);
        sheet.map(|sheet| sheet.name.clone()).unwrap_or_default()
    };
    let before = title(book);
    let transaction = book.rename_sheet(sheet, name);
    scratch.commit(transaction)?;
    Ok(vec![Change {
        at: quote_sheet(&before),
        after: title(scratch.model()),
        before,
        ..Change::default()
    }])
}

/// Ширина всех столбцов и высота всех строк адреса.
pub(super) fn resize(
    scratch: &mut Scratch<Workbook>,
    at: &str,
    width: Option<f64>,
    height: Option<f64>,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    let book = scratch.model();
    let (sheet, range) = super::sheets::resolve(book, at)?;
    if width.is_none() && height.is_none() {
        return Err(CommandError::invalid(&Phrase::new(
            "нужно поле width или height",
            "field width or height is needed",
        )));
    }
    // Высота миллиона строк записалась бы в файл построчно.
    if height.is_some() && range.rows() > MAX_RESIZED {
        return Err(CommandError::invalid(&Phrase::new(
            "для height нужны номера строк, не больше 10000 за раз",
            "height needs row numbers, up to 10000 at once",
        )));
    }
    let columns = range.start.column..=range.end.column;
    let rows = range.start.row..=range.end.row;
    let mut operations = Vec::new();
    if width.is_some() {
        operations.extend(columns.map(|column| Operation::SetWidth {
            sheet,
            column,
            width,
        }));
    }
    if height.is_some() {
        operations.extend(rows.map(|row| Operation::SetHeight { sheet, row, height }));
    }
    let label = Phrase::new("Размер", "Size");
    let size = |width: Option<f64>, height: Option<f64>| {
        let width = width.map(|width| tr!(language, "ширина: {width}", "width: {width}"));
        let height = height.map(|height| tr!(language, "высота: {height}", "height: {height}"));
        let parts: Vec<String> = width.into_iter().chain(height).collect();
        parts.join(", ")
    };
    let layout = book.layout(sheet);
    let known = |sizes: &BTreeMap<u32, f64>, index: u32, default: f64| {
        sizes.get(&index).copied().unwrap_or(default)
    };
    let before = layout.map(|layout| {
        let old_width = known(&layout.widths, range.start.column, layout.default_width);
        let old_height = known(&layout.heights, range.start.row, layout.default_height);
        size(width.map(|_| old_width), height.map(|_| old_height))
    });
    scratch.commit(SheetsTransaction::new(label, operations))?;
    Ok(vec![Change {
        at: at.to_owned(),
        before: before.unwrap_or_default(),
        after: size(width, height),
        ..Change::default()
    }])
}

pub(super) fn check(book: &Workbook, sheet: SheetId, scope: LockScope) -> Result<(), CommandError> {
    match book.structure_lock(sheet, scope) {
        Some(reason) => Err(CommandError::new(
            ErrorCode::Unsupported,
            &ro_sheets::EditError::Locked(reason),
        )),
        None => Ok(()),
    }
}

/// Удаляемые ячейки построчно, чтобы потеря была видна до применения.
pub(super) fn content(
    book: &Workbook,
    sheet: SheetId,
    is_removed: &dyn Fn(Cell) -> bool,
    language: Language,
) -> String {
    let Some(data) = book.book.sheet(sheet) else {
        return String::new();
    };
    let mut cells: Vec<_> = data
        .values()
        .map(|(cell, _)| cell)
        .filter(|cell| is_removed(*cell))
        .collect();
    cells.sort_unstable_by_key(|cell| (cell.row, cell.column));
    let mut output = String::new();
    let mut row = None;
    for cell in cells {
        if let Some(known) = row {
            output.push_str(if known == cell.row { " | " } else { "\n" });
        }
        row = Some(cell.row);
        output.push_str(&book.shown(CellKey::new(sheet, cell), language).text);
        if output.chars().count() > MAX_CONTENT {
            output = output.chars().take(MAX_CONTENT).collect();
            output.push('…');
            break;
        }
    }
    output
}
