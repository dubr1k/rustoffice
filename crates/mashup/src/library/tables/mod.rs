//! Функции `Table.*`: столбцы, строки, соединения и перестройка формы.

pub(super) mod columns;
pub(super) mod fuzzy;
pub(super) mod join;
pub(super) mod rows;
pub(super) mod shape;

use std::sync::Arc;

use super::{names_of, wrong_type};
use crate::fault::Fault;
use crate::kind::{Base, Kind};
use crate::table::{Names, Row as Line, Table};
use crate::value::{Cell, Value};

/// Имена и типы столбцов: число, список имён или тип таблицы.
pub(super) fn schema(value: &Value, width: usize) -> Result<(Arc<Names>, Arc<[Kind]>), Fault> {
    let plain = |names: Arc<Names>| {
        let kinds = vec![Kind::ANY; names.len()].into();
        (names, kinds)
    };
    Ok(match value {
        Value::Null => plain(Names::numbered(width)),
        Value::Number(count) => plain(Names::numbered(count.clamp(0.0, 16_384.0) as usize)),
        Value::Type(Kind {
            base: Base::Table | Base::Record,
            parts: Some(parts),
            ..
        }) => {
            let (names, kinds): (Vec<_>, Vec<_>) = parts.iter().cloned().unzip();
            (Names::new(names)?, kinds.into())
        }
        other => plain(Names::new(names_of(other)?)?),
    })
}

fn table_value(table: Table) -> Cell {
    Ok(Value::Table(table))
}

/// Добавляет к строкам по одной ячейке.
fn appended(table: &Table, name: &str, kind: Kind, cells: Vec<Cell>) -> Result<Table, Fault> {
    let mut names = table.names.list().to_vec();
    names.push(name.into());
    let mut kinds = table.kinds.to_vec();
    kinds.push(kind);
    let rows = table
        .rows
        .iter()
        .zip(cells)
        .map(|(row, cell)| row.iter().cloned().chain([cell]).collect())
        .collect();
    Ok(Table::typed(Names::new(names)?, kinds.into(), rows))
}

fn places(table: &Table, names: &[Arc<str>]) -> Result<Vec<usize>, Fault> {
    names.iter().map(|name| table.names.require(name)).collect()
}

/// Ключ строки по выбранным столбцам.
fn row_key(row: &Line, places: &[usize]) -> Result<Vec<u8>, Fault> {
    crate::value::key_of(places.iter().map(|at| &row[*at]))
}

fn as_table(value: &Value) -> Result<Table, Fault> {
    match value {
        Value::Table(table) => Ok(table.clone()),
        other => Err(wrong_type(other, "table")),
    }
}
