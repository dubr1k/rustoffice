//! Книга в том виде, в каком её сможет хранить Excel 97–2003.

use std::collections::{HashMap, HashSet};

use ro_calc::syntax::{PrintStyle, print};
use ro_calc::{Cell, ErrorKind, Formula, FormulaKind, Range, Value};
use ro_ledger::{Entry, Ledger, Sheet};
use ro_ptg::{Encoded, Kind, error_code, error_of};

use super::loss::{Loss, Losses};
use super::names::Links;
use crate::XlsError;

/// Последние строка и столбец листа.
pub const LAST_ROW: u32 = 0xFFFF;
pub const LAST_COLUMN: u32 = 0xFF;
/// Больше ячеек у одной формулы массива не бывает.
const MAX_ARRAY: u64 = 1_000_000;

/// Ячейка книги: номер листа и место на нём.
pub type Place = (usize, Cell);

pub struct Prepared {
    pub ledger: Ledger,
    pub formulas: HashMap<Place, Encoded>,
    /// Ячейки формул массива и начало их области.
    pub members: HashMap<Place, Cell>,
}

/// Часть области, которая помещается на листе.
pub fn clip(range: Range) -> Option<Range> {
    let whole = Range::new(Cell::new(0, 0), Cell::new(LAST_ROW, LAST_COLUMN));
    range.intersection(&whole)
}

pub fn clipped(ranges: &[Range]) -> Vec<Range> {
    ranges.iter().copied().filter_map(clip).collect()
}

/// Готовит книгу. `skipped` — формулы, которые в прошлый раз прочитались не
/// так, как были записаны: от них остаются значения.
pub fn prepare(
    source: &Ledger,
    skipped: &HashSet<Place>,
    links: &mut Links,
    losses: &mut Losses,
) -> Result<Prepared, XlsError> {
    let mut ledger = source.clone();
    if ledger.has_tables {
        losses.add(Loss::Tables);
    }
    links.sheets = ledger.sheets.iter().map(|own| own.name.clone()).collect();
    names(&ledger, links, losses);
    let mut formulas = HashMap::new();
    let mut members = HashMap::new();
    for (index, sheet) in ledger.sheets.iter_mut().enumerate() {
        shrink(sheet, losses)?;
        links.sheet = Some(index);
        let cells: Vec<Cell> = sheet.cells.keys().copied().collect();
        for cell in cells {
            let Some(entry) = sheet.cells.get_mut(&cell) else {
                continue;
            };
            value(&mut entry.value, losses);
            let Some(formula) = entry.formula.clone() else {
                continue;
            };
            let place = (index, cell);
            let area = area(cell, formula.kind);
            let encoded = encode(&formula, cell, links)
                .filter(|_| !skipped.contains(&place))
                .filter(|_| area.is_none_or(|area| is_free(sheet, cell, area)));
            let Some(encoded) = encoded else {
                losses.add(Loss::Formula);
                if let Some(entry) = sheet.cells.get_mut(&cell) {
                    entry.formula = None;
                }
                continue;
            };
            formulas.insert(place, encoded);
            // Без сохранённого результата формула вернулась бы нулём.
            if let Some(entry) = sheet.cells.get_mut(&cell)
                && entry.value.is_blank()
            {
                entry.value = Value::text("");
            }
            for member in area.into_iter().flat_map(|area| area.cells()) {
                members.insert((index, member), cell);
                let entry = sheet.cells.entry(member).or_default();
                // Пустой результат массива файл хранит пустой строкой.
                if entry.value.is_blank() {
                    entry.value = Value::text("");
                }
            }
        }
    }
    links.sheet = None;
    Ok(Prepared {
        ledger,
        formulas,
        members,
    })
}

/// Область формулы массива.
fn area(cell: Cell, kind: FormulaKind) -> Option<Range> {
    let FormulaKind::Array { rows, columns } = kind else {
        return None;
    };
    let end = Cell::new(
        cell.row.saturating_add(rows.max(1) - 1),
        cell.column.saturating_add(columns.max(1) - 1),
    );
    Some(Range::new(cell, end))
}

/// Помещается ли массив на лист и нет ли в его области других формул.
fn is_free(sheet: &Sheet, start: Cell, area: Range) -> bool {
    let size = u64::from(area.rows()) * u64::from(area.columns());
    clip(area) == Some(area)
        && size <= MAX_ARRAY
        && area.cells().all(|cell| {
            let own = sheet.cells.get(&cell);
            cell == start || own.is_none_or(|entry| entry.formula.is_none())
        })
}

fn encode(formula: &Formula, cell: Cell, links: &mut Links) -> Option<Encoded> {
    let kind = match formula.kind {
        FormulaKind::Array { .. } => Kind::Array,
        _ => Kind::Cell,
    };
    links.encode(&print(&formula.expr, PrintStyle::file()), kind, cell)
}

fn value(value: &mut Value, losses: &mut Losses) {
    match value {
        Value::Number(number) if !number.is_finite() => *value = Value::Error(ErrorKind::Num),
        Value::Error(kind) if error_of(error_code(*kind)) != Some(*kind) => {
            losses.add(Loss::Error);
            *value = Value::Error(ErrorKind::Value);
        }
        Value::Blank | Value::Number(_) | Value::Text(_) | Value::Bool(_) | Value::Error(_) => {}
        // Такие значения итогом ячейки не бывают.
        _ => *value = Value::Error(ErrorKind::Value),
    }
}

/// Убирает то, что не помещается на листе. Данные молча не отбрасываются.
fn shrink(sheet: &mut Sheet, losses: &mut Losses) -> Result<(), XlsError> {
    let fits = |cell: &Cell| cell.row <= LAST_ROW && cell.column <= LAST_COLUMN;
    let has_data = |entry: &Entry| !entry.value.is_blank() || entry.formula.is_some();
    let count = sheet.cells.len();
    if sheet
        .cells
        .iter()
        .any(|(cell, entry)| !fits(cell) && has_data(entry))
    {
        return Err(XlsError::TooWide(sheet.name.clone()));
    }
    sheet.cells.retain(|cell, _| fits(cell));
    let merged = clipped(&sheet.merged);
    let merged: Vec<Range> = merged.into_iter().filter(|own| !own.is_single()).collect();
    let rows = sheet.rows.len();
    sheet.rows.retain(|row, _| *row <= LAST_ROW);
    if count != sheet.cells.len() || merged != sheet.merged || rows != sheet.rows.len() {
        losses.add(Loss::Clipped);
    }
    sheet.merged = merged;
    // Столбцы за краем обычно лишь продолжают оформление всего листа.
    sheet.columns.retain(|own| own.first <= LAST_COLUMN);
    for own in &mut sheet.columns {
        own.last = own.last.min(LAST_COLUMN);
    }
    sheet.columns.sort_by_key(|own| own.first);
    Ok(())
}

/// Имена заводятся до формул: по их номерам формулы и ссылаются.
fn names(ledger: &Ledger, links: &mut Links, losses: &mut Losses) {
    // Печать и автофильтр описаны у листов.
    let is_service = |name: &str| name.to_ascii_lowercase().starts_with("_xlnm");
    let own: Vec<_> = ledger
        .names
        .iter()
        .filter(|name| !is_service(&name.name))
        .map(|name| {
            let index = links.define(&name.name, name.sheet, name.is_hidden);
            (index, name)
        })
        .collect();
    for (index, name) in own {
        links.sheet = name.sheet;
        let text = print(&name.formula.expr, PrintStyle::file());
        match links.encode(&text, Kind::Name, Cell::default()) {
            Some(formula) => links.set_formula(index, formula),
            None => losses.add(Loss::Name),
        }
    }
}

/// Формулы, которые после чтения отличаются от записанных.
pub fn different(own: &Ledger, other: &Ledger) -> HashSet<Place> {
    let mut output = HashSet::new();
    for (index, (own, other)) in own.sheets.iter().zip(&other.sheets).enumerate() {
        for (cell, entry) in &own.cells {
            let Some(formula) = &entry.formula else {
                continue;
            };
            let again = other.cells.get(cell);
            let again = again.and_then(|entry| entry.formula.as_ref());
            let is_same = again
                .is_some_and(|again| again.source == formula.source && again.kind == formula.kind);
            if !is_same {
                output.insert((index, *cell));
            }
        }
    }
    output
}
