//! Листы XLSX: добавить, скопировать, удалить, переставить и скрыть.

use ro_calc::SheetId;
use ro_calc::syntax::quote_sheet;
use ro_i18n::{Language, Phrase, tr};
use ro_sheets::{LockScope, SheetVisibility, SheetsTransaction, Workbook};

use super::{message, sheet_lines, structure};
use crate::scratch::Scratch;
use crate::{Change, CommandError, Edit};

pub(super) fn apply(
    scratch: &mut Scratch<Workbook>,
    edit: &Edit,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    match edit {
        Edit::AddSheet { name, after } => add(scratch, name.as_deref(), after.as_deref(), language),
        Edit::CopySheet { at, name } => copy(scratch, at, name.as_deref(), language),
        Edit::DeleteSheet { at } => delete(scratch, at, language),
        Edit::MoveSheet { at, to } => shift(scratch, at, *to),
        Edit::SetHidden { at, hidden } => match sheet_lines::whole_lines(scratch.model(), at) {
            Some(lines) => sheet_lines::hide(scratch, at, lines, *hidden, language),
            None => hide(scratch, at, *hidden, language),
        },
        _ => Ok(Vec::new()),
    }
}

/// Лист по имени. Адрес ячейки не подходит: из-за опечатки нельзя удалить
/// весь лист.
pub(super) fn named(book: &Workbook, at: &str) -> Result<SheetId, CommandError> {
    let name = at
        .trim_end_matches('!')
        .trim_matches('\'')
        .replace("''", "'");
    if let Some(sheet) = book.book.sheet_by_name(&name) {
        return Ok(sheet.id);
    }
    super::sheets::resolve(book, at)?;
    Err(CommandError::invalid(&Phrase::new(
        "нужно имя листа без адреса ячеек, например «Итоги»",
        "a sheet name without cells is needed, for example \"Totals\"",
    )))
}

fn title(book: &Workbook, sheet: SheetId) -> String {
    let data = book.book.sheet(sheet);
    data.map(|data| data.name.clone()).unwrap_or_default()
}

fn commit(
    scratch: &mut Scratch<Workbook>,
    edit: impl FnOnce(&Workbook) -> Result<SheetsTransaction, ro_sheets::EditError>,
) -> Result<(), CommandError> {
    let edit = edit(scratch.model()).map_err(|error| message(&error))?;
    scratch.commit(edit)
}

/// Новый лист: его имя становится известно только после правки.
fn created(scratch: &Scratch<Workbook>, known: &[SheetId]) -> Option<SheetId> {
    let layouts = &scratch.model().layouts;
    let mut sheets = layouts.iter().map(|layout| layout.id);
    sheets.find(|sheet| !known.contains(sheet))
}

fn all(book: &Workbook) -> Vec<SheetId> {
    book.layouts.iter().map(|layout| layout.id).collect()
}

fn add(
    scratch: &mut Scratch<Workbook>,
    name: Option<&str>,
    after: Option<&str>,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    let book = scratch.model();
    let after = after.map(|after| named(book, after)).transpose()?;
    let known = all(book);
    commit(scratch, |book| book.add_sheet(name, after))?;
    let sheet = created(scratch, &known).unwrap_or_default();
    Ok(vec![Change {
        at: quote_sheet(&title(scratch.model(), sheet)),
        after: language.pick("новый лист", "new sheet").to_owned(),
        ..Change::default()
    }])
}

fn copy(
    scratch: &mut Scratch<Workbook>,
    at: &str,
    name: Option<&str>,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    let book = scratch.model();
    let source = named(book, at)?;
    structure::check(book, source, LockScope::Copy)?;
    let known = all(book);
    let from = title(book, source);
    commit(scratch, |book| book.copy_sheet(source, name))?;
    let book = scratch.model();
    let sheet = created(scratch, &known).unwrap_or_default();
    let tables = book.book.tables().iter().filter(|t| t.sheet == sheet);
    let tables: Vec<&str> = tables.map(|table| table.name.as_str()).collect();
    let mut after = tr!(
        language,
        "копия листа «{from}»",
        "a copy of sheet \"{from}\""
    );
    if !tables.is_empty() {
        let tables = tables.join(", ");
        after += &tr!(language, ", таблицы: {tables}", ", tables: {tables}");
    }
    Ok(vec![Change {
        at: quote_sheet(&title(book, sheet)),
        after,
        ..Change::default()
    }])
}

fn delete(
    scratch: &mut Scratch<Workbook>,
    at: &str,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    let book = scratch.model();
    let sheet = named(book, at)?;
    structure::check(book, sheet, LockScope::Remove)?;
    let name = title(book, sheet);
    let before = structure::content(book, sheet, &|_| true, language);
    commit(scratch, |book| book.remove_sheet(sheet))?;
    Ok(vec![Change {
        at: quote_sheet(&name),
        before,
        after: language.pick("лист удалён", "sheet deleted").to_owned(),
        ..Change::default()
    }])
}

/// `to` — номер среди всех листов, включая скрытые, с единицы.
fn shift(
    scratch: &mut Scratch<Workbook>,
    at: &str,
    to: usize,
) -> Result<Vec<Change>, CommandError> {
    let book = scratch.model();
    let sheet = named(book, at)?;
    if to == 0 || to > book.layouts.len() {
        return Err(CommandError::invalid(&Phrase::new(
            "нет такого места среди листов: номера идут с единицы",
            "no such position among the sheets: numbers start at 1",
        )));
    }
    let place = |book: &Workbook| book.sheet_index(sheet).map_or(0, |index| index + 1);
    let before = place(book).to_string();
    commit(scratch, |book| book.move_sheet(sheet, to - 1))?;
    let book = scratch.model();
    Ok(vec![Change {
        at: quote_sheet(&title(book, sheet)),
        before,
        after: place(book).to_string(),
        ..Change::default()
    }])
}

fn hide(
    scratch: &mut Scratch<Workbook>,
    at: &str,
    hidden: bool,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    let book = scratch.model();
    let sheet = named(book, at)?;
    let state = |book: &Workbook| {
        let shown = book
            .layout(sheet)
            .is_some_and(|layout| layout.visibility == SheetVisibility::Visible);
        match shown {
            true => language.pick("виден", "visible"),
            false => language.pick("скрыт", "hidden"),
        }
        .to_owned()
    };
    let before = state(book);
    commit(scratch, |book| book.show_sheet(sheet, !hidden))?;
    let book = scratch.model();
    Ok(vec![Change {
        at: quote_sheet(&title(book, sheet)),
        before,
        after: state(book),
        ..Change::default()
    }])
}
