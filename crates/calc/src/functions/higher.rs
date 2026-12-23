//! Функции, принимающие LAMBDA.

use super::Row;
use crate::eval::Call;
use crate::value::{Array, ErrorKind, Value};

type Output = Result<Value, ErrorKind>;

pub(super) const TABLE: &[Row] = &[
    ("MAP", "aa+", map),
    ("REDUCE", "rar", |c| fold(c, false)),
    ("SCAN", "rar", |c| fold(c, true)),
    ("BYROW", "ar", |c| by_line(c, true)),
    ("BYCOL", "ar", |c| by_line(c, false)),
    ("MAKEARRAY", "ssr", make_array),
];

/// Результат функции обязан быть одним значением.
fn single(value: Value) -> Value {
    match value {
        Value::Array(array) if array.len() == 1 => array.get(0, 0).clone(),
        Value::Array(_) | Value::Lambda(_) | Value::Reference(_) => Value::Error(ErrorKind::Calc),
        other => other,
    }
}

fn map(call: &mut Call<'_, '_>) -> Output {
    let last = call.len() - 1;
    if last == 0 || !matches!(call.raw(last), Value::Lambda(_)) {
        return Err(ErrorKind::Value);
    }
    let mut sources = Vec::with_capacity(last);
    for index in 0..last {
        sources.push(call.array(index)?);
    }
    let rows = sources
        .iter()
        .map(|source| source.rows())
        .max()
        .unwrap_or(1);
    let columns = sources
        .iter()
        .map(|source| source.columns())
        .max()
        .unwrap_or(1);
    let mut cells = Vec::with_capacity(rows * columns);
    for row in 0..rows {
        for column in 0..columns {
            let arguments = sources
                .iter()
                .map(|source| {
                    if row < source.rows() && column < source.columns() {
                        source.get(row, column).clone()
                    } else {
                        Value::Error(ErrorKind::Na)
                    }
                })
                .collect();
            cells.push(single(call.invoke(last, arguments)));
        }
    }
    Ok(Value::array(Array::new(rows, columns, cells)))
}

fn fold(call: &mut Call<'_, '_>, keep_steps: bool) -> Output {
    let array = call.array(1)?;
    let start = call.raw(0).clone();
    let mut total = call.evaluator.dereference(start);
    let mut steps = Vec::with_capacity(if keep_steps { array.len() } else { 0 });
    for (index, cell) in array.cells().iter().enumerate() {
        // Без начального значения первым становится первый элемент.
        total = if index == 0 && matches!(total, Value::Missing) {
            cell.clone()
        } else {
            call.invoke(2, vec![total, cell.clone()])
        };
        if keep_steps {
            steps.push(single(total.clone()));
        }
    }
    Ok(if keep_steps {
        Value::array(Array::new(array.rows(), array.columns(), steps))
    } else {
        total
    })
}

fn by_line(call: &mut Call<'_, '_>, rows: bool) -> Output {
    let array = call.array(0)?;
    let count = if rows { array.rows() } else { array.columns() };
    let mut cells = Vec::with_capacity(count);
    for index in 0..count {
        let line = if rows {
            Array::row(array.row_slice(index).to_vec())
        } else {
            Array::column(array.column_values(index).cloned().collect())
        };
        cells.push(single(call.invoke(1, vec![Value::array(line)])));
    }
    Ok(Value::array(if rows {
        Array::column(cells)
    } else {
        Array::row(cells)
    }))
}

fn make_array(call: &mut Call<'_, '_>) -> Output {
    let (rows, columns) = (call.integer(0)?, call.integer(1)?);
    if rows < 1 || columns < 1 || rows.saturating_mul(columns) > crate::eval::MAX_ARRAY as i64 {
        return Err(ErrorKind::Value);
    }
    Ok(Value::array(Array::from_fn(
        rows as usize,
        columns as usize,
        |row, column| {
            let arguments = vec![
                Value::Number(row as f64 + 1.0),
                Value::Number(column as f64 + 1.0),
            ];
            single(call.invoke(2, arguments))
        },
    )))
}
