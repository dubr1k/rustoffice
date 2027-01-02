//! Поиск и работа со ссылками.

use std::cmp::Ordering;
use std::sync::Arc;

use super::Row;
use super::wildcard::Pattern;
use crate::address::{Area, Cell, CellKey, MAX_COLUMNS, MAX_ROWS, Range, column_name};
use crate::book::places::Mark;
use crate::coerce;
use crate::eval::Call;
use crate::syntax::{Expr, RefStyle, parse, quote_sheet};
use crate::value::{Array, ErrorKind, Value};

type Output = Result<Value, ErrorKind>;

pub(super) const TABLE: &[Row] = &[
    ("ROW", "r?", |c| position(c, true)),
    ("COLUMN", "r?", |c| position(c, false)),
    ("ROWS", "a", |c| Ok(Value::Number(size(c, 0)?.0 as f64))),
    ("COLUMNS", "a", |c| Ok(Value::Number(size(c, 0)?.1 as f64))),
    ("AREAS", "r", |c| {
        Ok(Value::Number(c.areas(0)?.len() as f64))
    }),
    ("ADDRESS", "sss?s?s?", address),
    ("INDEX", "ass?s?", index),
    ("OFFSET", "rsss?s?", offset),
    ("INDIRECT", "ss?", indirect),
    ("MATCH", "srs?", matches),
    ("VLOOKUP", "srss?", |c| table_lookup(c, false)),
    ("HLOOKUP", "srss?", |c| table_lookup(c, true)),
    ("LOOKUP", "saa?", lookup),
    ("XMATCH", "srs?s?", |c| {
        let mode = c.integer_or(2, 0)?;
        let search = c.integer_or(3, 1)?;
        let wanted = c.raw(0).clone();
        if let Some(found) = located_first(c, &wanted, mode, search) {
            return Ok(Value::Number(found.ok_or(ErrorKind::Na)? as f64 + 1.0));
        }
        let values = vector(c, 1)?;
        let found = find(&wanted, &values, mode, search)?;
        Ok(Value::Number(found.ok_or(ErrorKind::Na)? as f64 + 1.0))
    }),
    ("XLOOKUP", "rrrr?s?s?", extended_lookup),
    ("HYPERLINK", "sr?", |c| {
        let shown = usize::from(!c.is_missing(1));
        Ok(c.value(shown))
    }),
    ("TRANSPOSE", "a", |c| {
        Ok(Value::array(c.array(0)?.transposed()))
    }),
];

/// Размер аргумента без чтения ячеек.
fn size(call: &mut Call<'_, '_>, index: usize) -> Result<(usize, usize), ErrorKind> {
    Ok(match call.raw(index) {
        Value::Reference(_) => {
            let range = call.area(index)?.range;
            (range.rows() as usize, range.columns() as usize)
        }
        Value::Array(array) => (array.rows(), array.columns()),
        Value::Error(kind) => return Err(*kind),
        _ => (1, 1),
    })
}

fn position(call: &mut Call<'_, '_>, row: bool) -> Output {
    let home = call.home().cell;
    if call.is_missing(0) {
        return Ok(Value::Number(
            f64::from(if row { home.row } else { home.column }) + 1.0,
        ));
    }
    let area = call.area(0)?;
    let range = call.evaluator.clip(area).range;
    let numbers = |from: u32, to: u32| {
        (from..=to)
            .map(|n| Value::Number(f64::from(n) + 1.0))
            .collect()
    };
    Ok(Value::array(if row {
        Array::column(numbers(range.start.row, range.end.row))
    } else {
        Array::row(numbers(range.start.column, range.end.column))
    }))
}

fn address(call: &mut Call<'_, '_>) -> Output {
    let (row, column) = (call.integer(0)?, call.integer(1)?);
    let kind = call.integer_or(2, 1)?;
    let a1 = call.bool_or(3, true)?;
    let relative_ok = !a1;
    let row_ok =
        (1..=i64::from(MAX_ROWS)).contains(&row) || (relative_ok && kind != 1 && kind != 2);
    let column_ok =
        (1..=i64::from(MAX_COLUMNS)).contains(&column) || (relative_ok && kind != 1 && kind != 3);
    if !row_ok || !column_ok || !(1..=4).contains(&kind) {
        return Err(ErrorKind::Value);
    }
    let (row_fixed, column_fixed) = (matches!(kind, 1 | 2), matches!(kind, 1 | 3));
    let text = if a1 {
        let sign = |fixed: bool| if fixed { "$" } else { "" };
        format!(
            "{}{}{}{row}",
            sign(column_fixed),
            column_name(column as u32 - 1),
            sign(row_fixed)
        )
    } else {
        let part = |letter: char, value: i64, fixed: bool| {
            if fixed {
                format!("{letter}{value}")
            } else {
                format!("{letter}[{value}]")
            }
        };
        format!(
            "{}{}",
            part('R', row, row_fixed),
            part('C', column, column_fixed)
        )
    };
    if call.is_missing(4) {
        return Ok(Value::from(text));
    }
    let sheet = call.text(4)?;
    // Имя книги в скобках само по себе кавычек не требует.
    let plain = sheet
        .strip_prefix('[')
        .and_then(|own| own.split_once(']'))
        .filter(|(book, own)| quote_sheet(book) == *book && quote_sheet(own) == *own);
    Ok(Value::from(match plain {
        Some(_) => format!("{sheet}!{text}"),
        None => format!("{}!{text}", quote_sheet(&sheet)),
    }))
}

/// Номер строки или столбца: 0 означает «все», больше размера — #REF!.
fn slot(number: i64, limit: usize) -> Result<Option<usize>, ErrorKind> {
    match number {
        0 => Ok(None),
        n if n > 0 && n as usize <= limit => Ok(Some(n as usize - 1)),
        n if n < 0 => Err(ErrorKind::Value),
        _ => Err(ErrorKind::Ref),
    }
}

fn index(call: &mut Call<'_, '_>) -> Output {
    let first = call.integer_or(1, 0)?;
    let second = call.integer_or(2, 0)?;
    let only_one = call.len() < 3;
    let source = call.raw(0).clone();
    let (rows, columns) = match &source {
        Value::Reference(areas) => {
            let number = call.integer_or(3, 1)?;
            let area = usize::try_from(number - 1)
                .ok()
                .and_then(|at| areas.get(at))
                .ok_or(ErrorKind::Ref)?;
            (area.range.rows() as usize, area.range.columns() as usize)
        }
        Value::Array(array) => (array.rows(), array.columns()),
        Value::Error(kind) => return Err(*kind),
        _ => (1, 1),
    };
    if first < 0 || second < 0 {
        return Err(ErrorKind::Value);
    }
    // Обычная формула не может показать строку таблицы целиком.
    if only_one
        && rows > 1
        && columns > 1
        && matches!(source, Value::Reference(_))
        && call.evaluator.is_legacy()
    {
        return Err(ErrorKind::Ref);
    }
    // Для одной строки единственный номер означает столбец.
    let (row, column) = if only_one && rows == 1 && columns > 1 {
        (0, first)
    } else {
        (first, second)
    };
    let (row, column) = (slot(row, rows)?, slot(column, columns)?);
    if let Value::Reference(areas) = &source {
        let area = areas[call.integer_or(3, 1)? as usize - 1];
        let start = area.range.start;
        let end = area.range.end;
        let range = Range {
            start: Cell::new(
                row.map_or(start.row, |at| start.row + at as u32),
                column.map_or(start.column, |at| start.column + at as u32),
            ),
            end: Cell::new(
                row.map_or(end.row, |at| start.row + at as u32),
                column.map_or(end.column, |at| start.column + at as u32),
            ),
        };
        return Ok(Value::area(Area::new(area.sheet, range)));
    }
    let array = call.array(0)?;
    Ok(match (row, column) {
        (Some(row), Some(column)) => array.get(row, column).clone(),
        (Some(row), None) => Value::array(Array::row(array.row_slice(row).to_vec())),
        (None, Some(column)) => Value::array(Array::column(
            array.column_values(column).cloned().collect(),
        )),
        (None, None) => Value::Array(array),
    })
}

fn offset(call: &mut Call<'_, '_>) -> Output {
    let area = call.area(0)?;
    let (rows, columns) = (call.integer(1)?, call.integer(2)?);
    let height = call.integer_or(3, i64::from(area.range.rows()))?;
    let width = call.integer_or(4, i64::from(area.range.columns()))?;
    if height == 0 || width == 0 {
        return Err(ErrorKind::Ref);
    }
    let span = |start: i64, length: i64| {
        if length > 0 {
            (start, start + length - 1)
        } else {
            (start + length + 1, start)
        }
    };
    let (top, bottom) = span(i64::from(area.range.start.row) + rows, height);
    let (left, right) = span(i64::from(area.range.start.column) + columns, width);
    if top < 0 || left < 0 || bottom >= i64::from(MAX_ROWS) || right >= i64::from(MAX_COLUMNS) {
        return Err(ErrorKind::Ref);
    }
    Ok(Value::area(Area::new(
        area.sheet,
        Range::new(
            Cell::new(top as u32, left as u32),
            Cell::new(bottom as u32, right as u32),
        ),
    )))
}

fn indirect(call: &mut Call<'_, '_>) -> Output {
    let text = call.text(0)?;
    let style = if call.bool_or(1, true)? {
        RefStyle::A1
    } else {
        RefStyle::R1C1
    };
    let language = call.language();
    let home = call.home().cell;
    let expr = parse(&text, language, style, home).map_err(|_| ErrorKind::Ref)?;
    // Допустима только ссылка или имя, но не произвольное выражение.
    let mut simple = true;
    expr.visit(&mut |node| {
        simple &= matches!(
            node,
            Expr::Reference(_)
                | Expr::Name { .. }
                | Expr::Structured(_)
                | Expr::Spill(_)
                | Expr::Paren(_)
        );
    });
    if !simple {
        return Err(ErrorKind::Ref);
    }
    match call.evaluator.evaluate_reference(&expr) {
        value @ Value::Reference(_) => Ok(value),
        _ => Err(ErrorKind::Ref),
    }
}

/// Значения строки или столбца по порядку.
fn vector(call: &mut Call<'_, '_>, index: usize) -> Result<Vec<Value>, ErrorKind> {
    let array = call.array(index)?;
    if array.rows() != 1 && array.columns() != 1 {
        return Err(ErrorKind::Value);
    }
    Ok(array.cells().to_vec())
}

fn same_kind(a: &Value, b: &Value) -> bool {
    matches!(
        (a.bare(), b.bare()),
        (Value::Number(_), Value::Number(_))
            | (Value::Rich(_), Value::Rich(_))
            | (Value::Text(_), Value::Text(_))
            | (Value::Bool(_), Value::Bool(_))
    )
}

/// Двоичный поиск последнего значения, которое не больше искомого.
///
/// Порядок проверок повторяет Excel: в неупорядоченных данных от него зависит
/// ответ. Ячейки другого типа пропускаются.
fn approximate(wanted: &Value, values: &[Value], descending: bool) -> Option<usize> {
    let compared = |at: usize| {
        let own = &values[at];
        same_kind(own, wanted).then(|| {
            let order = coerce::compare(wanted, own);
            if descending { order.reverse() } else { order }
        })
    };
    // Границы стоят снаружи промежутка.
    let (mut low, mut high) = (0usize, values.len() + 1);
    'search: while high - low > 1 {
        let middle = usize::midpoint(low, high);
        let mut at = middle;
        let order = loop {
            match compared(at - 1) {
                Some(Ordering::Less) if at != middle && at + 1 == high => {
                    high = middle;
                    continue 'search;
                }
                Some(order) => break order,
                None => {
                    at += 1;
                    if at == high {
                        high = middle;
                        continue 'search;
                    }
                }
            }
        };
        match order {
            // Из равных подряд берётся последнее.
            Ordering::Equal => {
                let more = (at..high - 1)
                    .take_while(|next| compared(*next) == Some(Ordering::Equal))
                    .count();
                return Some(at - 1 + more);
            }
            Ordering::Less => high = at,
            Ordering::Greater => low = at,
        }
    }
    low.checked_sub(1)
}

fn exact(wanted: &Value, values: &[Value], wildcards: bool) -> Option<usize> {
    if let Value::Text(text) = wanted
        && wildcards
        && Pattern::has_wildcards(text)
    {
        let pattern = Pattern::new(text);
        return values
            .iter()
            .position(|value| matches!(value, Value::Text(text) if pattern.matches(text)));
    }
    values
        .iter()
        .position(|value| same_kind(value, wanted) && coerce::compare(value, wanted).is_eq())
}

/// Точный поиск по указателю столбца. Внешний `None` — указателя нет.
fn located(call: &mut Call<'_, '_>, area: Area, wanted: &Value) -> Option<Option<usize>> {
    if matches!(wanted, Value::Text(text) if Pattern::has_wildcards(text)) {
        return None;
    }
    let area = call.evaluator.clip(area);
    let rows = call.evaluator.rows_with(area, &Mark::of(wanted)?)?;
    let start = area.range.start;
    let found = rows.into_iter().find(|row| {
        let key = CellKey::new(area.sheet, Cell::new(*row, start.column));
        let value = call.evaluator.read(key);
        same_kind(&value, wanted) && coerce::compare(&value, wanted).is_eq()
    });
    Some(found.map(|row| (row - start.row) as usize))
}

/// То же для XLOOKUP и XMATCH, когда они ищут точное значение сверху вниз.
fn located_first(
    call: &mut Call<'_, '_>,
    wanted: &Value,
    mode: i64,
    search: i64,
) -> Option<Option<usize>> {
    let is_simple = matches!(
        wanted.bare(),
        Value::Number(_) | Value::Text(_) | Value::Bool(_)
    );
    if mode != 0 || search != 1 || !is_simple {
        return None;
    }
    let area = call.area(1).ok()?;
    located(call, area, wanted.bare())
}

/// Пустая искомая ячейка ведёт себя как ноль.
fn wanted(call: &mut Call<'_, '_>) -> Result<Value, ErrorKind> {
    match call.value(0) {
        Value::Error(kind) => Err(kind),
        Value::Blank | Value::Missing => Ok(Value::Number(0.0)),
        value => Ok(value.bare().clone()),
    }
}

fn matches(call: &mut Call<'_, '_>) -> Output {
    let wanted = wanted(call)?;
    let mode = call.number_or(2, 1.0)?;
    if mode == 0.0
        && let Ok(area) = call.area(1)
        && let Some(found) = located(call, area, &wanted)
    {
        return Ok(Value::Number(found.ok_or(ErrorKind::Na)? as f64 + 1.0));
    }
    let values = vector(call, 1).map_err(|kind| {
        if kind == ErrorKind::Value {
            ErrorKind::Na
        } else {
            kind
        }
    })?;
    let found = if mode == 0.0 {
        exact(&wanted, &values, true)
    } else {
        approximate(&wanted, &values, mode < 0.0)
    };
    Ok(Value::Number(found.ok_or(ErrorKind::Na)? as f64 + 1.0))
}

fn table_lookup(call: &mut Call<'_, '_>, horizontal: bool) -> Output {
    let wanted = wanted(call)?;
    let (rows, columns) = size(call, 1)?;
    if matches!(call.raw(1), Value::Text(_)) {
        call.number(1)?;
    }
    // Ошибка вычисления номера передаётся сразу. Границы таблицы важны,
    // только если найдено совпадение, в том числе при поиске по индексу.
    let number = call.integer(2)?;
    let offset = || {
        if number < 1 {
            Err(ErrorKind::Value)
        } else if number as usize > if horizontal { rows } else { columns } {
            Err(ErrorKind::Ref)
        } else {
            Ok(number as usize - 1)
        }
    };
    // Пропущенный признак поиска — это ЛОЖЬ, а отсутствующий — ИСТИНА.
    let close = if call.len() > 3 && call.is_missing(3) {
        false
    } else {
        call.bool_or(3, true)?
    };
    if !matches!(call.raw(1), Value::Reference(_) | Value::Array(_)) {
        return Err(ErrorKind::Na);
    }
    if !close
        && !horizontal
        && let Ok(area) = call.area(1)
    {
        let (mut keys, start) = (area.range, area.range.start);
        keys.end.column = start.column;
        if let Some(found) = located(call, Area::new(area.sheet, keys), &wanted) {
            let at = found.ok_or(ErrorKind::Na)?;
            return pick(call, 1, at, offset()?);
        }
    }
    // Из диапазона читаем только ключи и одну ячейку результата.
    let keys: Vec<Value> = match call.raw(1).clone() {
        Value::Reference(_) => {
            let area = call.evaluator.clip(call.area(1)?);
            let mut range = area.range;
            if horizontal {
                range.end.row = range.start.row;
            } else {
                range.end.column = range.start.column;
            }
            call.evaluator
                .array_of(Area::new(area.sheet, range))?
                .cells()
                .to_vec()
        }
        _ => {
            let array = call.array(1)?;
            if horizontal {
                array.row_slice(0).to_vec()
            } else {
                array.column_values(0).cloned().collect()
            }
        }
    };
    let found = if close {
        approximate(&wanted, &keys, false)
    } else {
        exact(&wanted, &keys, true)
    };
    let at = found.ok_or(ErrorKind::Na)?;
    let (row, column) = if horizontal {
        (offset()?, at)
    } else {
        (at, offset()?)
    };
    pick(call, 1, row, column)
}

/// Одна ячейка аргумента-таблицы.
fn pick(call: &mut Call<'_, '_>, index: usize, row: usize, column: usize) -> Output {
    match call.raw(index).clone() {
        Value::Reference(_) => {
            let area = call.area(index)?;
            let start = area.range.start;
            let cell = Cell::new(start.row + row as u32, start.column + column as u32);
            // Ответ — значение, а не ссылка: пустая ячейка для И и ИЛИ — ложь.
            Ok(call.evaluator.read(CellKey::new(area.sheet, cell)))
        }
        _ => Ok(call.array(index)?.get(row, column).clone()),
    }
}

fn lookup(call: &mut Call<'_, '_>) -> Output {
    let wanted = wanted(call)?;
    let array = call.array(1)?;
    let (rows, columns) = (array.rows(), array.columns());
    if call.is_missing(2) {
        // Форма массива ищет в первой строке или столбце, отвечает из последних.
        let wide = columns > rows;
        let keys: Vec<Value> = if wide {
            array.row_slice(0).to_vec()
        } else {
            array.column_values(0).cloned().collect()
        };
        let at = approximate(&wanted, &keys, false).ok_or(ErrorKind::Na)?;
        return Ok(if wide {
            array.get(rows - 1, at)
        } else {
            array.get(at, columns - 1)
        }
        .clone());
    }
    if rows != 1 && columns != 1 {
        return Err(ErrorKind::Na);
    }
    let at = approximate(&wanted, array.cells(), false).ok_or(ErrorKind::Na)?;
    let results = call.array(2)?;
    if results.rows() != 1 && results.columns() != 1 {
        return Err(ErrorKind::Na);
    }
    Ok(results
        .cells()
        .get(at)
        .cloned()
        .unwrap_or(Value::Error(ErrorKind::Na)))
}

/// Поиск XLOOKUP и XMATCH. Возвращает номер значения.
fn find(
    wanted: &Value,
    values: &[Value],
    mode: i64,
    search: i64,
) -> Result<Option<usize>, ErrorKind> {
    let wanted = wanted.bare();
    if let Value::Error(kind) = wanted {
        return Err(*kind);
    }
    if !matches!(mode, -1..=3) || !matches!(search, -2 | -1 | 1 | 2) {
        return Err(ErrorKind::Value);
    }
    let blank = matches!(wanted, Value::Blank | Value::Missing);
    let equal = |value: &Value| {
        if blank {
            matches!(value, Value::Blank) || matches!(value, Value::Text(text) if text.is_empty())
        } else {
            same_kind(value, wanted) && coerce::compare(value, wanted).is_eq()
        }
    };
    if search.abs() == 2 && mode != 2 {
        return Ok(sorted_search(wanted, values, mode, search < 0));
    }
    let pattern = match wanted {
        Value::Text(text) if mode == 2 => Some(Pattern::new(text)),
        _ => None,
    };
    let regex = match wanted {
        Value::Text(text) if mode == 3 => Some(super::regex::compile(text, false)?),
        _ => None,
    };
    let fits = |value: &Value| match (&pattern, &regex, value) {
        (Some(pattern), _, Value::Text(text)) => pattern.matches(text),
        (_, Some(regex), Value::Text(text)) => super::regex::is_match(regex, text),
        (Some(_), _, _) | (_, Some(_), _) => false,
        _ => equal(value),
    };
    let found = if search < 0 {
        values.iter().rposition(fits)
    } else {
        values.iter().position(fits)
    };
    if found.is_some() || !matches!(mode, -1 | 1) {
        return Ok(found);
    }
    // Ближайшее меньшее или большее значение.
    let direction = if mode < 0 {
        Ordering::Less
    } else {
        Ordering::Greater
    };
    let mut best: Option<usize> = None;
    let order: Box<dyn Iterator<Item = usize>> = if search < 0 {
        Box::new((0..values.len()).rev())
    } else {
        Box::new(0..values.len())
    };
    for at in order {
        if same_kind(&values[at], wanted)
            && coerce::compare(&values[at], wanted) == direction
            && best.is_none_or(|known| {
                coerce::compare(&values[at], &values[known]) == direction.reverse()
            })
        {
            best = Some(at);
        }
    }
    Ok(best)
}

fn sorted_search(wanted: &Value, values: &[Value], mode: i64, descending: bool) -> Option<usize> {
    let before = |value: &Value| {
        let order = coerce::compare(value, wanted);
        if descending {
            order.is_gt()
        } else {
            order.is_lt()
        }
    };
    let at = values.partition_point(before);
    if values
        .get(at)
        .is_some_and(|value| coerce::compare(value, wanted).is_eq())
    {
        return Some(at);
    }
    let smaller = if descending {
        Some(at)
    } else {
        at.checked_sub(1)
    };
    let larger = if descending {
        at.checked_sub(1)
    } else {
        Some(at)
    };
    match mode {
        -1 => smaller.filter(|at| *at < values.len()),
        1 => larger.filter(|at| *at < values.len()),
        _ => None,
    }
}

fn extended_lookup(call: &mut Call<'_, '_>) -> Output {
    let mode = call.integer_or(4, 0)?;
    let search = call.integer_or(5, 1)?;
    let wanted = call.raw(0).clone();
    let wanted = call.evaluator.dereference(wanted);
    let quick = located_first(call, &wanted, mode, search);
    // Столбец целиком нужен, только если его не заменил указатель.
    let keys = match quick {
        Some(_) => Vec::new(),
        None => vector(call, 1)?,
    };
    let vertical = size(call, 1)?.1 == 1;
    let (rows, columns) = size(call, 2)?;
    let expected = if vertical { rows } else { columns };
    let full = size(call, 1)?;
    if expected != if vertical { full.0 } else { full.1 } {
        return Err(ErrorKind::Value);
    }
    if let Value::Array(many) = &wanted {
        let results = call.array(2)?;
        let cells = many
            .cells()
            .iter()
            .map(|one| match find(one, &keys, mode, search) {
                Ok(Some(at)) => if vertical {
                    results.get(at, 0)
                } else {
                    results.get(0, at)
                }
                .clone(),
                Ok(None) => not_found(call).into(),
                Err(kind) => Value::Error(kind),
            })
            .collect();
        return Ok(Value::array(Array::new(many.rows(), many.columns(), cells)));
    }
    let found = match quick {
        Some(found) => found,
        None => find(&wanted, &keys, mode, search)?,
    };
    let Some(at) = found else {
        return not_found(call);
    };
    if let Value::Reference(_) = call.raw(2) {
        // Ссылка в ответе позволяет строить диапазоны: XLOOKUP(..):XLOOKUP(..).
        let area = call.area(2)?;
        let mut range = area.range;
        if vertical {
            range.start.row += at as u32;
            range.end.row = range.start.row;
        } else {
            range.start.column += at as u32;
            range.end.column = range.start.column;
        }
        return Ok(Value::area(Area::new(area.sheet, range)));
    }
    let results = call.array(2)?;
    let line = if vertical {
        Array::row(results.row_slice(at).to_vec())
    } else {
        Array::column(results.column_values(at).cloned().collect())
    };
    Ok(if line.len() == 1 {
        line.get(0, 0).clone()
    } else {
        Value::Array(Arc::new(line))
    })
}

fn not_found(call: &mut Call<'_, '_>) -> Output {
    if call.is_missing(3) {
        Err(ErrorKind::Na)
    } else {
        Ok(call.raw(3).clone())
    }
}
