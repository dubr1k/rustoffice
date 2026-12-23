//! Таблицы Excel для CLI и MCP. Адрес — имя таблицы или ячейка в ней.

use ro_calc::{CellKey, Range, SheetId};
use ro_i18n::{Language, Phrase, tr};
use ro_sheets::{
    ColumnTotal, Operation, SheetTable, SheetsTransaction, TableEdit, TableStyle, Workbook,
};
use serde_json::{Map, Value, json};

use super::message;
use super::sheets::{resolve, whole};
use crate::scratch::Scratch;
use crate::{Change, CommandError, Edit, Item, TableSettings};

fn find(book: &Workbook, at: &str) -> Result<SheetTable, CommandError> {
    if let Some(known) = book.table(at.trim()) {
        return Ok(known);
    }
    let (sheet, range) = resolve(book, at)?;
    let known = book.table_at(CellKey::new(sheet, range.start));
    let known = known.filter(|own| own.table.range.intersection(&range) == Some(range));
    known.ok_or_else(|| {
        CommandError::invalid(&Phrase::new(
            "здесь нет таблицы Excel, создайте её операцией create_table",
            "there is no Excel table here, make one with create_table",
        ))
    })
}

/// Имя стиля Excel. Пустого места или опечатки в файле быть не должно.
fn style(name: &str) -> Result<Option<String>, CommandError> {
    let name = name.trim();
    if name == "none" {
        return Ok(None);
    }
    let known = TableStyle::parse(name).or_else(|| TableStyle::parse(&format!("TableStyle{name}")));
    known.map(|own| Some(own.name())).ok_or_else(|| {
        CommandError::invalid(&Phrase::new(
            "стиль таблицы: Light1–Light21, Medium1–Medium28, Dark1–Dark11 или none",
            "table style: Light1 to Light21, Medium1 to Medium28, Dark1 to Dark11 or none",
        ))
    })
}

fn area(book: &Workbook, own: &SheetTable) -> String {
    let start = book.address(CellKey::new(own.table.sheet, own.table.range.start));
    format!("{start}:{}", own.table.range.end)
}

fn totals(book: &Workbook, own: &SheetTable) -> Map<String, Value> {
    let columns = own.table.columns.iter().enumerate();
    let totals = columns.filter_map(|(index, column)| {
        let total = match book.column_total(&own.table, index) {
            ColumnTotal::Empty => return None,
            ColumnTotal::Label(text) => text,
            ColumnTotal::Kind(kind) => kind.title().get(Language::English).to_lowercase(),
            ColumnTotal::Custom(text) => format!("={text}"),
        };
        Some((column.name.clone(), json!(total)))
    });
    totals.collect()
}

fn item(book: &Workbook, own: &SheetTable) -> Item {
    let columns = own.table.columns.iter().map(|column| column.name.as_str());
    let flags = [
        ("first_column", own.look.first_column),
        ("last_column", own.look.last_column),
        ("banded_rows", own.look.banded_rows),
        ("banded_columns", own.look.banded_columns),
    ];
    let mut item = Item::new(own.table.name.clone(), "table", String::new())
        .with("range", area(book, own))
        .with("columns", columns.collect::<Vec<_>>())
        .maybe("header", (!own.table.has_header).then_some(false))
        .maybe("totals", own.table.has_totals.then(|| totals(book, own)))
        .maybe("style", own.look.style.clone())
        .maybe("locked", own.look.is_linked.then_some(true));
    for (name, is_on) in flags {
        item = item.maybe(name, is_on.then_some(true));
    }
    item
}

/// Таблицы книги для её оглавления.
pub(super) fn outline(book: &Workbook) -> Vec<Item> {
    let sheets = book.layouts.iter().map(|layout| layout.id);
    let tables = sheets.flat_map(|sheet| book.tables(sheet));
    tables.map(|own| item(book, &own)).collect()
}

fn summary(book: &Workbook, own: &SheetTable, language: Language) -> String {
    let columns = own.table.columns.iter().map(|column| column.name.as_str());
    let columns: Vec<&str> = columns.collect();
    let mut output = format!(
        "{}, {}: {}",
        own.table.name,
        area(book, own),
        columns.join(", ")
    );
    if own.table.has_totals {
        let totals = totals(book, own).into_iter();
        let totals = totals.map(|(name, total)| match total {
            Value::String(text) => format!("{name} — {text}"),
            _ => name,
        });
        let totals = totals.collect::<Vec<_>>().join("; ");
        output += &tr!(language, "; итоги: {totals}", "; totals: {totals}");
    }
    let style = own.look.style.as_deref();
    let style = style.unwrap_or(language.pick("без стиля", "no style"));
    format!("{output}; {style}")
}

/// Все ли правки остаются внутри разрешённой области. Вставка строки сдвигает
/// соседние ячейки, поэтому для ограниченной области она закрыта.
fn stays(edit: &SheetsTransaction, home: SheetId, scope: Range) -> bool {
    edit.operations.iter().all(|operation| match operation {
        Operation::Restructure { .. } => false,
        Operation::SetCell { key, .. } | Operation::SetStyle { key, .. } => {
            key.sheet == home && scope.contains(key.cell)
        }
        Operation::SetTable {
            table: Some(own), ..
        } => holds(scope, own.table.range) && own.table.sheet == home,
        _ => true,
    })
}

fn holds(scope: Range, range: Range) -> bool {
    scope.contains(range.start) && scope.contains(range.end)
}

pub(super) fn covers(book: &Workbook, scope: &str, edit: &Edit) -> bool {
    let Ok((home, scope)) = resolve(book, scope) else {
        return false;
    };
    if let Edit::CreateTable {
        at,
        name,
        header,
        style: look,
    } = edit
    {
        let made = create(book, at, name.as_deref(), *header, look.as_deref());
        return made.is_ok_and(|made| stays(&made, home, scope));
    }
    let at = match edit {
        Edit::SetTable(own) => &own.at,
        Edit::RemoveTable { at } => at,
        _ => return false,
    };
    let Ok(own) = find(book, at) else {
        return false;
    };
    if own.table.sheet != home || !holds(scope, own.table.range) {
        return false;
    }
    let Edit::SetTable(settings) = edit else {
        return true;
    };
    let Ok(edits) = plan(book, &own, settings) else {
        return false;
    };
    // Место итогов после смены размера заранее не проверить.
    if settings.to.is_some() && settings.totals == Some(true) {
        return false;
    }
    edits.iter().all(|edit| match edit {
        TableEdit::Resize(_) | TableEdit::Totals(_) => {
            let edit = book.edit_table(&own.table.name, edit);
            edit.is_ok_and(|edit| stays(&edit, home, scope))
        }
        _ => true,
    })
}

fn create(
    book: &Workbook,
    at: &str,
    name: Option<&str>,
    header: Option<bool>,
    look: Option<&str>,
) -> Result<SheetsTransaction, CommandError> {
    let (sheet, range) = resolve(book, at)?;
    let own = look.map(style).transpose()?;
    let named = own.clone().flatten();
    let made = book.add_table(&whole(sheet, range), name, header, named.as_deref());
    let mut made = made.map_err(|error| message(&error))?;
    if own == Some(None)
        && let Some(Operation::SetTable {
            table: Some(own), ..
        }) = made.operations.last_mut()
    {
        own.look.style = None;
    }
    Ok(made)
}

/// Правки по порядку: сначала имя и размер, потом итоги и вид.
fn plan(
    book: &Workbook,
    own: &SheetTable,
    settings: &TableSettings,
) -> Result<Vec<TableEdit>, CommandError> {
    let mut edits = Vec::new();
    if let Some(to) = &settings.to {
        let found = book.parse_range(to, own.table.sheet);
        let found = found.filter(|(sheet, _)| *sheet == own.table.sheet);
        let (_, range) = found.ok_or_else(|| CommandError::unknown_address(to))?;
        edits.push(TableEdit::Resize(range));
    }
    edits.extend(settings.totals.map(TableEdit::Totals));
    if let Some(look) = &settings.style {
        edits.push(TableEdit::Style(style(look)?));
    }
    edits.extend(settings.first_column.map(TableEdit::FirstColumn));
    edits.extend(settings.last_column.map(TableEdit::LastColumn));
    edits.extend(settings.banded_rows.map(TableEdit::BandedRows));
    edits.extend(settings.banded_columns.map(TableEdit::BandedColumns));
    if settings.column.is_some() != settings.total.is_some() {
        return Err(CommandError::invalid(&Phrase::new(
            "укажите column и total вместе",
            "set column and total together",
        )));
    }
    edits.extend(settings.name.clone().map(TableEdit::Rename));
    Ok(edits)
}

pub(super) fn apply(
    scratch: &mut Scratch<Workbook>,
    edit: &Edit,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    match edit {
        Edit::CreateTable {
            at,
            name,
            header,
            style,
        } => {
            let made = create(
                scratch.model(),
                at,
                name.as_deref(),
                *header,
                style.as_deref(),
            )?;
            scratch.commit(made)?;
            let book = scratch.model();
            let made = book.book.tables().last();
            let made = made.and_then(|table| book.table(&table.name));
            let change = made.map(|own| Change {
                at: own.table.name.clone(),
                after: summary(book, &own, language),
                ..Change::default()
            });
            Ok(change.into_iter().collect())
        }
        Edit::SetTable(settings) => set(scratch, settings, language),
        Edit::RemoveTable { at } => {
            let own = find(scratch.model(), at)?;
            let before = summary(scratch.model(), &own, language);
            let done = scratch
                .model()
                .edit_table(&own.table.name, &TableEdit::ToRange);
            scratch.commit(done.map_err(|error| message(&error))?)?;
            Ok(vec![Change {
                at: own.table.name.clone(),
                before,
                after: language
                    .pick("обычный диапазон", "an ordinary range")
                    .to_owned(),
                ..Change::default()
            }])
        }
        _ => Ok(Vec::new()),
    }
}

fn set(
    scratch: &mut Scratch<Workbook>,
    settings: &TableSettings,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    let own = find(scratch.model(), &settings.at)?;
    let before = summary(scratch.model(), &own, language);
    let mut edits = plan(scratch.model(), &own, settings)?;
    let mut name = own.table.name.clone();
    if let (Some(column), Some(total)) = (&settings.column, settings.total) {
        // Строка итогов к этому времени уже включена, имя ещё прежнее.
        let title = column.trim().to_lowercase();
        let mut columns = own.table.columns.iter();
        let index = columns.position(|known| known.name.to_lowercase() == title);
        let index = index.ok_or_else(|| {
            CommandError::invalid(&Phrase::new(
                "в column нужен заголовок столбца этой таблицы",
                "column needs a heading of this table",
            ))
        })?;
        let edit = TableEdit::Total {
            column: own.table.range.start.column + index as u32,
            kind: total.kind(),
        };
        let place = edits.len() - usize::from(settings.name.is_some());
        edits.insert(place, edit);
    }
    for edit in &edits {
        let done = scratch.model().edit_table(&name, edit);
        scratch.commit(done.map_err(|error| message(&error))?)?;
        if let TableEdit::Rename(title) = edit {
            title.trim().clone_into(&mut name);
        }
    }
    let book = scratch.model();
    let after = book.table(&name).map(|own| summary(book, &own, language));
    Ok(vec![Change {
        at: name,
        before,
        after: after.unwrap_or_default(),
        ..Change::default()
    }])
}
