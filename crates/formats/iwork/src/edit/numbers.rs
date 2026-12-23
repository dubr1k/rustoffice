//! Правки таблиц Numbers.

use std::rc::Rc;

use ro_calc::Value;
use ro_i18n::{Language, Phrase};
use ro_ledger::{Entry, Ledger, Sheet};

use super::{Edits, Kept, text};
use crate::file::File;
use crate::table::{self, Cells};
use crate::{IworkError, numbers};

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

/// Какой лист новой книги был этим: по имени, а переименованный — по месту.
fn pair<'a>(before: &Ledger, after: &'a Ledger, index: usize) -> Option<&'a Sheet> {
    let name = &before.sheets[index].name;
    let known = after.sheets.iter().find(|own| own.name == *name);
    known.or_else(|| {
        let own = after.sheets.get(index)?;
        let is_new = before.sheets.iter().all(|known| known.name != own.name);
        (is_new && before.sheets.len() == after.sheets.len()).then_some(own)
    })
}

/// `before` и `after` — исходная и нынешняя книга, записанные в XLSX и
/// прочитанные одинаково.
pub fn write(
    file: &File,
    language: Language,
    before: &Ledger,
    after: &Ledger,
) -> Result<(Vec<u8>, Vec<Phrase>), IworkError> {
    let (own, _, tables) = numbers::read(file, language)?;
    if own.sheets.len() != before.sheets.len() {
        return Err(IworkError::Unverified);
    }
    let mut edits = Edits::new(file);
    let names =
        |own: &Ledger| -> Vec<String> { own.sheets.iter().map(|own| own.name.clone()).collect() };
    if names(before) != names(after) {
        edits.keep(Kept::Order);
    }
    for (index, table) in tables.into_iter().enumerate() {
        let Some(new) = pair(before, after, index) else {
            continue;
        };
        let cells = sheet(&before.sheets[index], new, &mut edits);
        match table {
            _ if cells.is_empty() => {}
            Some(id) => edits.table(id, cells),
            // На листе с фигурами таблицы нет.
            None => edits.keep(Kept::Size),
        }
    }
    edits.save()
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
