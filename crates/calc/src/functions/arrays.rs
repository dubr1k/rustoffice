//! Функции динамических массивов.

use std::collections::HashMap;

use super::Row;
use crate::coerce;
use crate::eval::{Call, MAX_ARRAY};
use crate::numeric;
use crate::order::{Rank, RankedKey, sorted_order};
use crate::value::{Array, ErrorKind, Value};

type Output = Result<Value, ErrorKind>;

pub(super) const TABLE: &[Row] = &[
    ("SEQUENCE", "ss?s?s?", sequence),
    ("RANDARRAY", "s?s?s?s?s?", random_array),
    ("FILTER", "aar?", filter),
    ("SORT", "ar?r?s?", sort),
    ("SORTBY", "aar?r*", sort_by),
    ("UNIQUE", "as?s?", unique),
    ("TAKE", "arr?", |c| take(c, true)),
    ("DROP", "arr?", |c| take(c, false)),
    ("CHOOSECOLS", "a(r)+", |c| choose(c, false)),
    ("CHOOSEROWS", "a(r)+", |c| choose(c, true)),
    ("EXPAND", "ass?r?", expand),
    ("HSTACK", "a+", |c| stack(c, false)),
    ("VSTACK", "a+", |c| stack(c, true)),
    ("TOCOL", "as?s?", |c| flatten(c, true)),
    ("TOROW", "as?s?", |c| flatten(c, false)),
    ("WRAPROWS", "asr?", |c| wrap(c, true)),
    ("WRAPCOLS", "asr?", |c| wrap(c, false)),
    ("TRIMRANGE", "rs?s?", trim_range),
];

/// Размер нового массива. Пустой массив Excel заменяет ошибкой #CALC!.
fn dimension(value: i64) -> Result<usize, ErrorKind> {
    match value {
        0 => Err(ErrorKind::Calc),
        1..=1_048_576 => Ok(value as usize),
        _ => Err(ErrorKind::Value),
    }
}

fn checked(rows: usize, columns: usize) -> Result<(), ErrorKind> {
    if rows.saturating_mul(columns) > MAX_ARRAY {
        Err(ErrorKind::Num)
    } else {
        Ok(())
    }
}

fn sequence(call: &mut Call<'_, '_>) -> Output {
    let rows = dimension(call.integer_or(0, 1)?)?;
    let columns = dimension(call.integer_or(1, 1)?)?;
    let start = call.number_or(2, 1.0)?;
    let step = call.number_or(3, 1.0)?;
    checked(rows, columns)?;
    Ok(Value::array(Array::from_fn(
        rows,
        columns,
        |row, column| {
            Value::number(numeric::round15(
                start + step * (row * columns + column) as f64,
            ))
        },
    )))
}

fn random_array(call: &mut Call<'_, '_>) -> Output {
    let rows = dimension(call.integer_or(0, 1)?)?;
    let columns = dimension(call.integer_or(1, 1)?)?;
    let (low, high) = (call.number_or(2, 0.0)?, call.number_or(3, 1.0)?);
    let whole = call.bool_or(4, false)?;
    if low > high || (whole && (low.fract() != 0.0 || high.fract() != 0.0)) {
        return Err(ErrorKind::Value);
    }
    checked(rows, columns)?;
    Ok(Value::array(Array::from_fn(rows, columns, |_, _| {
        let random = call.random();
        Value::number(if whole {
            low + (random * (high - low + 1.0)).floor()
        } else {
            low + random * (high - low)
        })
    })))
}

/// Собирает массив из выбранных строк исходного.
fn rows_of(array: &Array, order: &[usize]) -> Array {
    let cells = order
        .iter()
        .flat_map(|row| array.row_slice(*row).iter().cloned())
        .collect();
    Array::new(order.len(), array.columns(), cells)
}

fn columns_of(array: &Array, order: &[usize]) -> Array {
    Array::from_fn(array.rows(), order.len(), |row, column| {
        array.get(row, order[column]).clone()
    })
}

fn filter(call: &mut Call<'_, '_>) -> Output {
    let array = call.array(0)?;
    let include = call.array(1)?;
    let language = call.language();
    let by_rows = include.columns() == 1 && include.rows() == array.rows();
    let by_columns = include.rows() == 1 && include.columns() == array.columns();
    if !by_rows && !by_columns {
        return Err(ErrorKind::Value);
    }
    let mut kept = Vec::new();
    for (index, flag) in include.cells().iter().enumerate() {
        if coerce::to_bool(flag, language)? {
            kept.push(index);
        }
    }
    if kept.is_empty() {
        return if call.is_missing(2) {
            Err(ErrorKind::Calc)
        } else {
            Ok(call.raw(2).clone())
        };
    }
    Ok(Value::array(if by_rows {
        rows_of(&array, &kept)
    } else {
        columns_of(&array, &kept)
    }))
}

/// Числа из аргумента, который может быть массивом.
fn integers(call: &mut Call<'_, '_>, index: usize) -> Result<Vec<i64>, ErrorKind> {
    let language = call.language();
    let array = call.array(index)?;
    array
        .cells()
        .iter()
        .map(|cell| Ok(coerce::to_number(cell, language)?.trunc() as i64))
        .collect()
}

fn sort(call: &mut Call<'_, '_>) -> Output {
    let array = call.array(0)?;
    let keys = if call.is_missing(1) {
        vec![1]
    } else {
        integers(call, 1)?
    };
    let orders = if call.is_missing(2) {
        vec![1]
    } else {
        integers(call, 2)?
    };
    let by_column = call.bool_or(3, false)?;
    let width = if by_column {
        array.rows()
    } else {
        array.columns()
    };
    if keys.iter().any(|key| *key < 1 || *key as usize > width)
        || orders.iter().any(|order| order.abs() != 1)
        || (orders.len() != 1 && orders.len() != keys.len())
    {
        return Err(ErrorKind::Value);
    }
    let count = if by_column {
        array.columns()
    } else {
        array.rows()
    };
    let ranked: Vec<RankedKey> = keys
        .iter()
        .enumerate()
        .map(|(index, key)| {
            let key = *key as usize - 1;
            let descending = orders.get(index).or(orders.first()) == Some(&-1);
            let value = |line: usize| match by_column {
                true => array.get(key, line),
                false => array.get(line, key),
            };
            let ranks = (0..count).map(|line| Rank::new(value(line)));
            (ranks.collect(), descending)
        })
        .collect();
    let order = sorted_order(count, &ranked);
    Ok(Value::array(if by_column {
        columns_of(&array, &order)
    } else {
        rows_of(&array, &order)
    }))
}

fn sort_by(call: &mut Call<'_, '_>) -> Output {
    let array = call.array(0)?;
    let mut keys = Vec::new();
    for index in (1..call.len()).step_by(2) {
        let key = call.array(index)?;
        let direction = call.integer_or(index + 1, 1)?;
        if direction.abs() != 1 {
            return Err(ErrorKind::Value);
        }
        keys.push((key, direction < 0));
    }
    let by_rows = keys
        .iter()
        .all(|(key, _)| key.columns() == 1 && key.rows() == array.rows());
    let by_columns = keys
        .iter()
        .all(|(key, _)| key.rows() == 1 && key.columns() == array.columns());
    if !by_rows && !by_columns {
        return Err(ErrorKind::Value);
    }
    let count = if by_rows {
        array.rows()
    } else {
        array.columns()
    };
    let ranked: Vec<RankedKey> = keys
        .iter()
        .map(|(key, descending)| (key.cells().iter().map(Rank::new).collect(), *descending))
        .collect();
    let order = sorted_order(count, &ranked);
    Ok(Value::array(if by_rows {
        rows_of(&array, &order)
    } else {
        columns_of(&array, &order)
    }))
}

/// Ключ, одинаковый для значений, которые Excel считает равными.
pub(super) fn identity(value: &Value) -> String {
    match value.bare() {
        // Сущности с одним текстом различаются полями.
        Value::Rich(rich) => format!("r{:?}{:?}", rich.plain(), rich.fields()),
        Value::Number(number) => format!("n{}", numeric::round15(*number)),
        Value::Text(text) => format!("t{}", text.to_lowercase()),
        Value::Bool(flag) => format!("b{flag}"),
        Value::Error(kind) => format!("e{kind}"),
        _ => "_".into(),
    }
}

fn unique(call: &mut Call<'_, '_>) -> Output {
    let array = call.array(0)?;
    let by_column = call.bool_or(1, false)?;
    let once = call.bool_or(2, false)?;
    let count = if by_column {
        array.columns()
    } else {
        array.rows()
    };
    let mut seen: HashMap<Vec<String>, usize> = HashMap::new();
    let mut order: Vec<(usize, Vec<String>)> = Vec::new();
    for index in 0..count {
        let key: Vec<String> = if by_column {
            array.column_values(index).map(identity).collect()
        } else {
            array.row_slice(index).iter().map(identity).collect()
        };
        let times = seen.entry(key.clone()).or_default();
        *times += 1;
        if *times == 1 {
            order.push((index, key));
        }
    }
    let kept: Vec<usize> = order
        .into_iter()
        .filter(|(_, key)| !once || seen[key] == 1)
        .map(|(index, _)| index)
        .collect();
    if kept.is_empty() {
        return Err(ErrorKind::Calc);
    }
    Ok(Value::array(if by_column {
        columns_of(&array, &kept)
    } else {
        rows_of(&array, &kept)
    }))
}

fn take(call: &mut Call<'_, '_>, keep: bool) -> Output {
    let array = call.array(0)?;
    let mut bounds = [(0, array.rows()), (0, array.columns())];
    for (index, (start, end)) in bounds.iter_mut().enumerate() {
        if call.is_missing(index + 1) {
            continue;
        }
        let count = call.integer(index + 1)?;
        let size = *end;
        let amount = (count.unsigned_abs() as usize).min(size);
        (*start, *end) = match (keep, count >= 0) {
            (true, true) => (0, amount),
            (true, false) => (size - amount, size),
            (false, true) => (amount, size),
            (false, false) => (0, size - amount),
        };
        if *start >= *end {
            return Err(ErrorKind::Calc);
        }
    }
    let [(top, bottom), (left, right)] = bounds;
    Ok(Value::array(Array::from_fn(
        bottom - top,
        right - left,
        |row, column| array.get(top + row, left + column).clone(),
    )))
}

fn choose(call: &mut Call<'_, '_>, rows: bool) -> Output {
    let array = call.array(0)?;
    let size = if rows { array.rows() } else { array.columns() } as i64;
    let mut order = Vec::new();
    for index in 1..call.len() {
        for number in integers(call, index)? {
            let at = if number < 0 {
                size + number
            } else {
                number - 1
            };
            if number == 0 || !(0..size).contains(&at) {
                return Err(ErrorKind::Value);
            }
            order.push(at as usize);
        }
    }
    Ok(Value::array(if rows {
        rows_of(&array, &order)
    } else {
        columns_of(&array, &order)
    }))
}

fn expand(call: &mut Call<'_, '_>) -> Output {
    let array = call.array(0)?;
    let rows = dimension(call.integer_or(1, array.rows() as i64)?)?;
    let columns = dimension(call.integer_or(2, array.columns() as i64)?)?;
    if rows < array.rows() || columns < array.columns() {
        return Err(ErrorKind::Value);
    }
    checked(rows, columns)?;
    let pad = padding(call, 3);
    Ok(Value::array(Array::from_fn(
        rows,
        columns,
        |row, column| {
            if row < array.rows() && column < array.columns() {
                array.get(row, column).clone()
            } else {
                pad.clone()
            }
        },
    )))
}

fn padding(call: &mut Call<'_, '_>, index: usize) -> Value {
    if call.is_missing(index) {
        Value::Error(ErrorKind::Na)
    } else {
        call.value(index)
    }
}

fn stack(call: &mut Call<'_, '_>, vertical: bool) -> Output {
    let mut parts = Vec::with_capacity(call.len());
    for index in 0..call.len() {
        match call.raw(index) {
            Value::Error(kind) => {
                parts.push(std::sync::Arc::new(Array::filled(
                    1,
                    1,
                    Value::Error(*kind),
                )));
            }
            _ => parts.push(call.array(index)?),
        }
    }
    let rows = parts.iter().map(|part| part.rows());
    let columns = parts.iter().map(|part| part.columns());
    let (rows, columns) = if vertical {
        (rows.sum(), columns.max().unwrap_or(1))
    } else {
        (rows.max().unwrap_or(1), columns.sum::<usize>())
    };
    checked(rows, columns)?;
    let mut cells = vec![Value::Error(ErrorKind::Na); rows * columns];
    let mut shift = 0;
    for part in &parts {
        for row in 0..part.rows() {
            for column in 0..part.columns() {
                let (r, c) = if vertical {
                    (row + shift, column)
                } else {
                    (row, column + shift)
                };
                cells[r * columns + c] = part.get(row, column).clone();
            }
        }
        shift += if vertical {
            part.rows()
        } else {
            part.columns()
        };
    }
    Ok(Value::array(Array::new(rows, columns, cells)))
}

fn flatten(call: &mut Call<'_, '_>, vertical: bool) -> Output {
    let array = call.array(0)?;
    let ignore = call.integer_or(1, 0)?;
    let by_column = call.bool_or(2, false)?;
    if !(0..=3).contains(&ignore) {
        return Err(ErrorKind::Value);
    }
    let transposed;
    let source = if by_column {
        transposed = array.transposed();
        &transposed
    } else {
        array.as_ref()
    };
    let cells: Vec<Value> = source
        .cells()
        .iter()
        .filter(|cell| {
            !(matches!(ignore, 1 | 3) && cell.is_blank()
                || matches!(ignore, 2 | 3) && cell.is_error())
        })
        .cloned()
        .collect();
    if cells.is_empty() {
        return Err(ErrorKind::Calc);
    }
    Ok(Value::array(if vertical {
        Array::column(cells)
    } else {
        Array::row(cells)
    }))
}

fn wrap(call: &mut Call<'_, '_>, rows: bool) -> Output {
    let array = call.array(0)?;
    if array.rows() != 1 && array.columns() != 1 {
        return Err(ErrorKind::Value);
    }
    let count = call.integer(1)?;
    if count < 1 {
        return Err(ErrorKind::Num);
    }
    let count = (count as usize).min(array.len());
    let lines = array.len().div_ceil(count);
    let pad = padding(call, 2);
    let at = |line: usize, place: usize| {
        array
            .cells()
            .get(line * count + place)
            .unwrap_or(&pad)
            .clone()
    };
    Ok(Value::array(if rows {
        Array::from_fn(lines, count, at)
    } else {
        Array::from_fn(count, lines, |row, column| at(column, row))
    }))
}

fn trim_range(call: &mut Call<'_, '_>) -> Output {
    let array = call.array(0)?;
    let (rows, columns) = (call.integer_or(1, 3)?, call.integer_or(2, 3)?);
    if !(0..=3).contains(&rows) || !(0..=3).contains(&columns) {
        return Err(ErrorKind::Value);
    }
    let filled_row = |row: &usize| array.row_slice(*row).iter().any(|cell| !cell.is_blank());
    let filled_column = |column: &usize| array.column_values(*column).any(|cell| !cell.is_blank());
    let bounds = |size: usize, mode: i64, filled: &dyn Fn(&usize) -> bool| {
        let first = (0..size).find(|at| filled(at))?;
        let last = (0..size).rev().find(|at| filled(at))?;
        Some((
            if mode & 1 != 0 { first } else { 0 },
            if mode & 2 != 0 { last + 1 } else { size },
        ))
    };
    let (top, bottom) = bounds(array.rows(), rows, &filled_row).ok_or(ErrorKind::Ref)?;
    let (left, right) = bounds(array.columns(), columns, &filled_column).ok_or(ErrorKind::Ref)?;
    Ok(Value::array(Array::from_fn(
        bottom - top,
        right - left,
        |row, column| array.get(top + row, left + column).clone(),
    )))
}
