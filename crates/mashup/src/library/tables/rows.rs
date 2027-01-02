use std::sync::Arc;

use super::{places, row_key, schema, table_value};
use crate::eval::{Eval, contained, logical};
use crate::fault::Fault;
use crate::kind::{Base, Kind};
use crate::library::criteria::{Equation, Index, Key, keys, sort};
use crate::library::{ANY, Arguments, Row, names_of, pairs_of, values_of, wrong_type};
use crate::table::{Names, Row as Line, Table};
use crate::value::{Cell, Value};

pub(in crate::library) const TABLE: &[Row] = &[
    ("Table.AddRankColumn", 3, 4, |e, a| {
        let table = a.table(0)?;
        let keys = keys(a.at(2))?;
        let mode = match crate::library::option(a.at(3), "RankKind")? {
            Some(Value::Number(mode)) => *mode as i32,
            _ => 0,
        };
        let sorted = sorted(e, table, &keys)?;
        let mut cells = Vec::with_capacity(sorted.rows.len());
        let (mut rank, mut dense) = (0, 0);
        let mut last: Option<Vec<Value>> = None;
        for (at, row) in sorted.rows.iter().enumerate() {
            let record = sorted.record(row);
            let mut own = Vec::new();
            for key in &keys {
                own.push(select(e, &record, key)?);
            }
            let mut is_same = last.is_some();
            if let Some(last) = &last {
                for (a, b) in last.iter().zip(&own) {
                    is_same &= a.equals(b)?;
                }
            }
            if !is_same {
                rank = at + 1;
                dense += 1;
            }
            last = Some(own);
            let number = match mode {
                1 => dense,
                2 => at + 1,
                _ => rank,
            };
            cells.push(Ok(Value::Number(number as f64)));
        }
        table_value(super::appended(
            &sorted,
            a.text(1)?,
            Kind::new(Base::Number),
            cells,
        )?)
    }),
    ("Table.AlternateRows", 4, 4, |_, a| {
        let (offset, skip, take) = (a.count(1)?, a.count(2)?, a.count(3)?);
        let cycle = (skip + take).max(1);
        filtered(a.table(0)?, |at, _| {
            Ok(at < offset || (at - offset) % cycle >= skip)
        })
    }),
    ("Table.ApproximateRowCount", 1, 1, |_, a| {
        Ok(Value::Number(a.table(0)?.rows.len() as f64))
    }),
    ("Table.Buffer", 1, 2, |_, a| {
        table_value(a.table(0)?.clone())
    }),
    ("Table.Contains", 2, 3, |e, a| {
        contains(e, a, std::slice::from_ref(a.at(1)), true)
    }),
    ("Table.ContainsAll", 2, 3, |e, a| {
        let wanted = values_of(a.list(1)?)?;
        contains(e, a, &wanted, true)
    }),
    ("Table.ContainsAny", 2, 3, |e, a| {
        let wanted = values_of(a.list(1)?)?;
        contains(e, a, &wanted, false)
    }),
    ("Table.Distinct", 1, 2, |e, a| {
        let table = a.table(0)?;
        if let Ok(names) = names_of(a.at(1)) {
            let places = places(table, &names)?;
            return distinct(table, &places);
        }
        if !a.has(1) {
            return distinct(table, &(0..table.width()).collect::<Vec<_>>());
        }
        let equation = column_equation(table, a.at(1), e)?;
        let mut index = Index::new(&equation.1);
        let mut rows = Vec::new();
        for row in table.rows.iter() {
            let value = part(table, row, &equation.0);
            let key = equation.1.select(e, &value)?;
            if index.insert(e, &key)?.1 {
                rows.push(row.clone());
            }
        }
        table_value(table.with_rows(rows))
    }),
    ("Table.FillDown", 2, 2, |_, a| fill(a, false)),
    ("Table.FillUp", 2, 2, |_, a| fill(a, true)),
    ("Table.FindText", 2, 2, |_, a| {
        let part = a.text(1)?;
        filtered(a.table(0)?, |_, row| {
            Ok(row
                .iter()
                .any(|cell| matches!(cell, Ok(Value::Text(text)) if text.contains(&**part))))
        })
    }),
    ("Table.First", 1, 2, |_, a| {
        let table = a.table(0)?;
        Ok(table
            .rows
            .first()
            .map_or_else(|| a.at(1).clone(), |row| table.record(row)))
    }),
    ("Table.FirstN", 2, 2, |e, a| {
        let table = a.table(0)?;
        let end = prefix(e, table, a.at(1), false)?;
        table_value(table.with_rows(table.rows[..end].to_vec()))
    }),
    ("Table.FirstValue", 1, 2, |_, a| {
        let table = a.table(0)?;
        match table.rows.first().and_then(|row| row.first()) {
            Some(cell) => cell.clone(),
            None => Ok(a.at(1).clone()),
        }
    }),
    ("Table.InsertRows", 3, 3, |_, a| {
        let table = a.table(0)?;
        let new = from_records(a.list(2)?, &Value::Null, false)?;
        let new = crate::eval::select_columns(&new, table.names.list(), false)?;
        let at = bounded(a.count(1)?, table)?;
        let mut rows = table.rows.to_vec();
        rows.splice(at..at, new.rows.iter().cloned());
        table_value(table.with_rows(rows))
    }),
    ("Table.IsDistinct", 1, 2, |_, a| {
        let table = a.table(0)?;
        let places = if a.has(1) {
            places(table, &a.names(1)?)?
        } else {
            (0..table.width()).collect()
        };
        let Value::Table(unique) = distinct(table, &places)? else {
            return Ok(Value::Logical(false));
        };
        Ok(Value::Logical(unique.rows.len() == table.rows.len()))
    }),
    ("Table.IsEmpty", 1, 1, |_, a| {
        Ok(Value::Logical(a.table(0)?.rows.is_empty()))
    }),
    ("Table.Last", 1, 2, |_, a| {
        let table = a.table(0)?;
        Ok(table
            .rows
            .last()
            .map_or_else(|| a.at(1).clone(), |row| table.record(row)))
    }),
    ("Table.LastN", 2, 2, |e, a| {
        let table = a.table(0)?;
        let count = prefix(e, table, a.at(1), true)?;
        table_value(table.with_rows(table.rows[table.rows.len() - count..].to_vec()))
    }),
    ("Table.MatchesAllRows", 2, 2, |e, a| {
        let table = a.table(0)?;
        for row in table.rows.iter() {
            if !logical(&e.call(a.at(1), &[table.record(row)])?)? {
                return Ok(Value::Logical(false));
            }
        }
        Ok(Value::Logical(true))
    }),
    ("Table.MatchesAnyRows", 2, 2, |e, a| {
        let table = a.table(0)?;
        for row in table.rows.iter() {
            if logical(&e.call(a.at(1), &[table.record(row)])?)? {
                return Ok(Value::Logical(true));
            }
        }
        Ok(Value::Logical(false))
    }),
    ("Table.Max", 2, 3, |e, a| {
        Ok(extreme(e, a, true)?.unwrap_or_else(|| a.at(2).clone()))
    }),
    ("Table.MaxN", 3, 3, |e, a| several(e, a, true)),
    ("Table.Min", 2, 3, |e, a| {
        Ok(extreme(e, a, false)?.unwrap_or_else(|| a.at(2).clone()))
    }),
    ("Table.MinN", 3, 3, |e, a| several(e, a, false)),
    ("Table.PositionOf", 2, 4, |_, a| {
        let table = a.table(0)?;
        let mut found = Vec::new();
        for (at, row) in table.rows.iter().enumerate() {
            if matches(table, row, a.at(1))? {
                found.push(at);
            }
        }
        Ok(occurrence(&found, a.number_or(2, 0.0)?))
    }),
    ("Table.PositionOfAny", 2, 4, |_, a| {
        let table = a.table(0)?;
        let wanted = values_of(a.list(1)?)?;
        let mut found = Vec::new();
        for (at, row) in table.rows.iter().enumerate() {
            let mut fits = false;
            for value in &wanted {
                fits = fits || matches(table, row, value)?;
            }
            if fits {
                found.push(at);
            }
        }
        Ok(occurrence(&found, a.number_or(2, 0.0)?))
    }),
    ("Table.Range", 2, 3, |_, a| {
        let table = a.table(0)?;
        let start = a.count(1)?.min(table.rows.len());
        let count = a.count_or(2, ANY)?.min(table.rows.len() - start);
        table_value(table.with_rows(table.rows[start..start + count].to_vec()))
    }),
    ("Table.RemoveFirstN", 1, 2, skip),
    ("Table.RemoveLastN", 1, 2, |e, a| {
        let table = a.table(0)?;
        let count = prefix(e, table, a.at(1), true)?;
        table_value(table.with_rows(table.rows[..table.rows.len() - count].to_vec()))
    }),
    ("Table.RemoveMatchingRows", 2, 3, |_, a| {
        let table = a.table(0)?;
        let wanted = values_of(a.list(1)?)?;
        filtered(table, |_, row| {
            for value in &wanted {
                if matches(table, row, value)? {
                    return Ok(false);
                }
            }
            Ok(true)
        })
    }),
    ("Table.RemoveRows", 2, 3, |_, a| {
        let table = a.table(0)?;
        let start = bounded(a.count(1)?, table)?;
        let count = a.count_or(2, 1)?;
        filtered(table, |at, _| Ok(at < start || at - start >= count))
    }),
    ("Table.RemoveRowsWithErrors", 1, 2, |_, a| {
        let table = a.table(0)?;
        let places = error_places(table, a)?;
        filtered(table, |_, row| Ok(places.iter().all(|at| row[*at].is_ok())))
    }),
    ("Table.Repeat", 2, 2, |e, a| {
        let (table, count) = (a.table(0)?, a.count(1)?);
        e.spend((table.rows.len() * table.width()).saturating_mul(count))?;
        let rows = std::iter::repeat_n(&table.rows, count)
            .flat_map(|rows| rows.iter().cloned())
            .collect();
        table_value(table.with_rows(rows))
    }),
    ("Table.ReplaceMatchingRows", 2, 3, |_, a| {
        let table = a.table(0)?;
        let pairs = pairs_of(a.at(1))?;
        let mut rows = Vec::new();
        for row in table.rows.iter() {
            let mut next = row.clone();
            for pair in &pairs {
                if matches(table, row, pair.at(0))? {
                    next = aligned(table, pair.at(1))?;
                    break;
                }
            }
            rows.push(next);
        }
        table_value(table.with_rows(rows))
    }),
    ("Table.ReplaceRows", 4, 4, |_, a| {
        let table = a.table(0)?;
        let start = bounded(a.count(1)?, table)?;
        let end = bounded(start + a.count(2)?, table)?;
        let mut new = Vec::new();
        for value in values_of(a.list(3)?)? {
            new.push(aligned(table, &value)?);
        }
        let mut rows = table.rows.to_vec();
        rows.splice(start..end, new);
        table_value(table.with_rows(rows))
    }),
    ("Table.ReverseRows", 1, 1, |_, a| {
        let table = a.table(0)?;
        table_value(table.with_rows(table.rows.iter().rev().cloned().collect()))
    }),
    ("Table.RowCount", 1, 1, |_, a| {
        Ok(Value::Number(a.table(0)?.rows.len() as f64))
    }),
    ("Table.SelectRows", 2, 2, |e, a| {
        let table = a.table(0)?;
        let mut rows = Vec::new();
        for row in table.rows.iter() {
            match e.call(a.at(1), &[table.record(row)])? {
                Value::Logical(true) => rows.push(row.clone()),
                // Сравнение с пустой ячейкой даёт null и строку не отбирает.
                Value::Logical(false) | Value::Null => {}
                other => return Err(wrong_type(&other, "logical")),
            }
        }
        table_value(table.with_rows(rows))
    }),
    ("Table.SelectRowsWithErrors", 1, 2, |_, a| {
        let table = a.table(0)?;
        let places = error_places(table, a)?;
        filtered(table, |_, row| {
            Ok(places.iter().any(|at| row[*at].is_err()))
        })
    }),
    ("Table.SingleRow", 1, 1, |_, a| {
        let table = a.table(0)?;
        match &table.rows[..] {
            [row] => Ok(table.record(row)),
            rows => Err(Fault::expression(
                format!("в таблице строк: {}, нужна одна", rows.len()),
                format!("the table has {} rows, expected one", rows.len()),
            )),
        }
    }),
    ("Table.Skip", 1, 2, skip),
    ("Table.Sort", 2, 2, |e, a| {
        let keys = keys(a.at(1))?;
        table_value(sorted(e, a.table(0)?, &keys)?)
    }),
    ("Table.Split", 2, 2, |_, a| {
        let (table, size) = (a.table(0)?, a.count(1)?.max(1));
        Ok(Value::list(
            table
                .rows
                .chunks(size)
                .map(|rows| Value::Table(table.with_rows(rows.to_vec()))),
        ))
    }),
    ("Table.SplitAt", 2, 2, |_, a| {
        let table = a.table(0)?;
        let at = a.count(1)?.min(table.rows.len());
        Ok(Value::list([
            Value::Table(table.with_rows(table.rows[..at].to_vec())),
            Value::Table(table.with_rows(table.rows[at..].to_vec())),
        ]))
    }),
    ("Table.StopFolding", 1, 1, |_, a| {
        table_value(a.table(0)?.clone())
    }),
    ("Table.TransformRows", 2, 2, |e, a| {
        let table = a.table(0)?;
        let mut output = Vec::with_capacity(table.rows.len());
        for row in table.rows.iter() {
            output.push(contained(e.call(a.at(1), &[table.record(row)]))?);
        }
        Ok(Value::List(output.into()))
    }),
];

fn filtered(table: &Table, mut keep: impl FnMut(usize, &Line) -> Result<bool, Fault>) -> Cell {
    let mut rows = Vec::new();
    for (at, row) in table.rows.iter().enumerate() {
        if keep(at, row)? {
            rows.push(row.clone());
        }
    }
    table_value(table.with_rows(rows))
}

fn bounded(at: usize, table: &Table) -> Result<usize, Fault> {
    if at <= table.rows.len() {
        return Ok(at);
    }
    Err(Fault::expression(
        "строка выходит за пределы таблицы",
        "the row is outside the table",
    ))
}

fn select(eval: &mut Eval<'_>, record: &Value, key: &Key) -> Cell {
    match &key.selector {
        Some(Value::Text(name)) => crate::eval::field(record, name, false),
        Some(selector) => eval.call(selector, std::slice::from_ref(record)),
        None => Ok(record.clone()),
    }
}

pub(super) fn sorted(eval: &mut Eval<'_>, table: &Table, keys: &[Key]) -> Result<Table, Fault> {
    let rows = sort(eval, &table.rows, keys, |eval, row, key| {
        select(eval, &table.record(row), key)
    })?;
    Ok(table.with_rows(rows))
}

fn extreme(eval: &mut Eval<'_>, a: &[Value], largest: bool) -> Result<Option<Value>, Fault> {
    let table = ranked(eval, a.table(0)?, a.at(1), largest)?;
    Ok(table.rows.first().map(|row| table.record(row)))
}

fn several(eval: &mut Eval<'_>, a: &[Value], largest: bool) -> Cell {
    let table = ranked(eval, a.table(0)?, a.at(1), largest)?;
    let end = prefix(eval, &table, a.at(2), false)?;
    table_value(table.with_rows(table.rows[..end].to_vec()))
}

fn ranked(
    eval: &mut Eval<'_>,
    table: &Table,
    criteria: &Value,
    largest: bool,
) -> Result<Table, Fault> {
    let mut keys = keys(criteria)?;
    for key in &mut keys {
        key.is_descending ^= largest;
    }
    sorted(eval, table, &keys)
}

/// Сколько строк с начала или конца подходит под число или условие.
fn prefix(
    eval: &mut Eval<'_>,
    table: &Table,
    rule: &Value,
    from_end: bool,
) -> Result<usize, Fault> {
    let length = table.rows.len();
    match rule {
        Value::Null => Ok(1.min(length)),
        Value::Number(_) => Ok(std::slice::from_ref(rule).count(0)?.min(length)),
        Value::Function(_) => {
            for at in 0..length {
                let row = &table.rows[if from_end { length - 1 - at } else { at }];
                if !logical(&eval.call(rule, &[table.record(row)])?)? {
                    return Ok(at);
                }
            }
            Ok(length)
        }
        other => Err(wrong_type(other, "number")),
    }
}

fn skip(eval: &mut Eval<'_>, a: &[Value]) -> Cell {
    let table = a.table(0)?;
    let start = prefix(eval, table, a.at(1), false)?;
    table_value(table.with_rows(table.rows[start..].to_vec()))
}

fn distinct(table: &Table, places: &[usize]) -> Cell {
    let mut seen = std::collections::HashSet::new();
    filtered(table, |_, row| Ok(seen.insert(row_key(row, places)?)))
}

/// `{"Столбец", Comparer.OrdinalIgnoreCase}` или функция для целой строки.
fn column_equation(
    table: &Table,
    value: &Value,
    eval: &mut Eval<'_>,
) -> Result<(Vec<usize>, Equation), Fault> {
    if let Value::List(items) = value {
        let items = values_of(items)?;
        let pair = match &items[..] {
            [Value::List(pair)] => values_of(pair)?,
            _ => items,
        };
        if let Value::Text(name) = pair.at(0) {
            let places = vec![table.names.require(name)?];
            return Ok((places, Equation::new(pair.at(1), eval)?));
        }
    }
    Ok(((0..table.width()).collect(), Equation::new(value, eval)?))
}

fn part(table: &Table, row: &Line, places: &[usize]) -> Value {
    if places.len() == table.width() {
        return table.record(row);
    }
    Value::List(places.iter().map(|at| row[*at].clone()).collect())
}

fn fill(a: &[Value], upwards: bool) -> Cell {
    let table = a.table(0)?;
    let places = places(table, &a.names(1)?)?;
    let mut rows: Vec<Vec<Cell>> = table.rows.iter().map(|row| row.to_vec()).collect();
    for at in places {
        let mut last = Ok(Value::Null);
        let count = rows.len();
        for index in 0..count {
            let row = &mut rows[if upwards { count - 1 - index } else { index }];
            if matches!(row[at], Ok(Value::Null)) {
                row[at] = last.clone();
            } else {
                last = row[at].clone();
            }
        }
    }
    table_value(table.with_rows(rows.into_iter().map(Arc::from).collect()))
}

fn error_places(table: &Table, a: &[Value]) -> Result<Vec<usize>, Fault> {
    if a.has(1) {
        places(table, &a.names(1)?)
    } else {
        Ok((0..table.width()).collect())
    }
}

/// Строка содержит все поля записи с теми же значениями.
/// Первое место, последнее или все. Без находок — минус один.
fn occurrence(found: &[usize], which: f64) -> Value {
    let one = |at: Option<&usize>| Value::Number(at.map_or(-1.0, |at| *at as f64));
    match which as i32 {
        0 => one(found.first()),
        1 => one(found.last()),
        _ => Value::list(found.iter().map(|at| Value::Number(*at as f64))),
    }
}

fn matches(table: &Table, row: &Line, wanted: &Value) -> Result<bool, Fault> {
    let Value::Record(wanted) = wanted else {
        return Err(wrong_type(wanted, "record"));
    };
    for (name, cell) in wanted.fields() {
        let at = table.names.require(name)?;
        if !row[at].clone()?.equals(&cell.clone()?)? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn contains(eval: &mut Eval<'_>, a: &[Value], wanted: &[Value], all: bool) -> Cell {
    let table = a.table(0)?;
    for value in wanted {
        eval.tick()?;
        let mut found = false;
        for row in table.rows.iter() {
            if matches(table, row, value)? {
                found = true;
                break;
            }
        }
        if found != all {
            return Ok(Value::Logical(!all));
        }
    }
    Ok(Value::Logical(all))
}

/// Запись в порядке столбцов таблицы.
fn aligned(table: &Table, value: &Value) -> Result<Line, Fault> {
    let Value::Record(record) = value else {
        return Err(wrong_type(value, "record"));
    };
    table
        .names
        .list()
        .iter()
        .map(|name| {
            record.get(name).cloned().ok_or_else(|| {
                Fault::expression(
                    format!("в записи нет поля {name}"),
                    format!("the record has no field {name}"),
                )
            })
        })
        .collect()
}

/// Таблица из записей. Без заданных столбцов берутся поля первой записи.
pub(super) fn from_records(records: &[Cell], columns: &Value, fills: bool) -> Result<Table, Fault> {
    let records = values_of(records)?;
    let (names, kinds) = match (columns, records.first()) {
        (Value::Null, Some(Value::Record(first))) => {
            let kinds = vec![Kind::ANY; first.names.len()].into();
            (first.names.clone(), kinds)
        }
        (Value::Null, None) => (Names::numbered(0), Arc::from([])),
        (Value::Null, Some(other)) => return Err(wrong_type(other, "record")),
        (columns, _) => schema(columns, 0)?,
    };
    let mut rows = Vec::with_capacity(records.len());
    for value in &records {
        let Value::Record(record) = value else {
            return Err(wrong_type(value, "record"));
        };
        let row: Result<Line, Fault> = names
            .list()
            .iter()
            .map(|name| match record.get(name) {
                Some(cell) => Ok(cell.clone()),
                None if fills => Ok(Ok(Value::Null)),
                None => Err(Fault::expression(
                    format!("в записи нет поля {name}"),
                    format!("the field '{name}' of the record wasn't found"),
                )),
            })
            .collect();
        rows.push(row?);
    }
    Ok(Table::typed(names, kinds, rows).with_schema(columns))
}
