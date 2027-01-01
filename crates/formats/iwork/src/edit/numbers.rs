//! Правки таблиц Numbers.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use ro_calc::{Cell, Value};
use ro_i18n::{Language, Phrase};
use ro_ledger::{Entry, Ledger, Sheet};
use ro_sheets::SheetVisibility;

use super::{Edits, Kept, text};
use crate::file::File;
use crate::table::{self, Cells};
use crate::{IworkError, ids, numbers};

fn formula(own: Option<&Entry>) -> Option<&str> {
    own?.formula.as_ref().map(|own| &*own.source)
}

fn value(own: &Value) -> Option<table::Entered> {
    Some(match own {
        Value::Blank => table::Entered::Blank,
        Value::Number(own) => table::Entered::Number(*own),
        Value::Bool(own) => table::Entered::Bool(*own),
        Value::Text(own) => table::Entered::Text(Rc::from(&**own)),
        Value::Error(_) => table::Entered::Error,
        _ => return None,
    })
}

fn names(book: &Ledger) -> impl Iterator<Item = &str> {
    book.sheets.iter().map(|own| own.name.as_str())
}

fn unchanged<'a>(
    own: &'a Sheet,
    changes: &'a HashSet<(u32, u32)>,
) -> impl Iterator<Item = (Cell, &'a Value, Option<&'a str>)> {
    own.cells
        .iter()
        .filter(|(cell, _)| !changes.contains(&(cell.row, cell.column)))
        .map(|(cell, entry)| (*cell, &entry.value, formula(Some(entry))))
}

/// `before` и `after` — исходная и нынешняя книга, записанные в XLSX и
/// прочитанные одинаково.
pub fn write(
    file: &File,
    language: Language,
    before: &Ledger,
    after: &Ledger,
) -> Result<(Vec<u8>, Vec<Phrase>), IworkError> {
    let (own, _, sources) = numbers::read(file, language)?;
    // После удаления и вставки нового листа индекс может остаться тем же.
    // У переименованных листов XLSX нет надёжной привязки к таблицам Numbers.
    if !names(&own).eq(names(before)) || !names(before).eq(names(after)) {
        return Err(IworkError::Structure);
    }
    // В формате Numbers нет прямого соответствия этим правам Excel.
    // Нельзя подтверждать сохранение остальных ячеек без их защиты.
    if before.protection != after.protection
        || before
            .sheets
            .iter()
            .zip(&after.sheets)
            .any(|(old, new)| old.extras.protection != new.extras.protection)
    {
        return Err(IworkError::UnsupportedEdit);
    }
    let mut edits = Edits::new(file);
    let mut tables = HashSet::new();
    let mut visibility = HashMap::new();
    let mut changed = Vec::new();
    for ((old, new), source) in before.sheets.iter().zip(&after.sheets).zip(sources) {
        if old.merged != new.merged || source.table.is_some_and(|id| !tables.insert(id)) {
            return Err(IworkError::Structure);
        }
        // Видимость общая для всех таблиц одного листа Numbers.
        let previous = visibility.insert(source.sheet, new.visibility);
        if previous.is_some_and(|known| known != new.visibility) {
            return Err(IworkError::UnsupportedEdit);
        }
        if previous.is_none() && old.visibility != new.visibility {
            let hidden = match new.visibility {
                SheetVisibility::Visible => false,
                SheetVisibility::Hidden => true,
                SheetVisibility::VeryHidden => return Err(IworkError::UnsupportedEdit),
            };
            edits.flag(source.sheet, ids::SHEET, 25, hidden)?;
        }
        let cells = sheet(old, new, &mut edits);
        changed.push(cells.keys().copied().collect::<HashSet<_>>());
        if !cells.is_empty() {
            edits.table(source.table.ok_or(IworkError::CellRange)?, cells);
        }
    }
    if !visibility
        .values()
        .any(|own| *own == SheetVisibility::Visible)
    {
        return Err(IworkError::UnsupportedEdit);
    }
    edits.checked(|file| {
        // Разные таблицы могут ссылаться на общие строки или хранилища.
        // Сверяем и те ячейки, которые пользователь не трогал.
        let Ok((read, _, _)) = numbers::read(file, language) else {
            return false;
        };
        names(&own).eq(names(&read))
            && after
                .sheets
                .iter()
                .zip(&read.sheets)
                .all(|(expected, read)| expected.visibility == read.visibility)
            && own
                .sheets
                .iter()
                .zip(&read.sheets)
                .zip(&changed)
                .all(|((old, new), changes)| unchanged(old, changes).eq(unchanged(new, changes)))
    })
}

fn sheet(before: &Sheet, after: &Sheet, edits: &mut Edits) -> Cells {
    let mut output = Cells::new();
    let mut places: Vec<_> = before.cells.keys().chain(after.cells.keys()).collect();
    places.sort_unstable();
    places.dedup();
    for cell in places {
        let (old, new) = (before.cells.get(cell), after.cells.get(cell));
        let blank = Value::Blank;
        let old_value = old.map_or(&blank, |own| &own.value);
        let new_value = new.map_or(&blank, |own| &own.value);
        let is_same_formula = formula(old) == formula(new);
        if is_same_formula && old_value == new_value {
            continue;
        }
        if !is_same_formula && formula(new).is_some() {
            edits.keep(Kept::Formula);
        }
        let keeps_formula = is_same_formula && formula(new).is_some();
        let own = match (value(new_value), new_value) {
            // Ошибку без формулы Numbers хранит только текстом.
            (Some(table::Entered::Error), Value::Error(own)) if !keeps_formula => text(own.code()),
            (Some(own), _) => own,
            (None, _) => {
                edits.keep(Kept::Text);
                continue;
            }
        };
        output.insert((cell.row, cell.column), (own, keeps_formula));
    }
    output
}
