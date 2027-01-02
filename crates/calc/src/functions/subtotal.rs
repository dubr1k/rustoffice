//! Промежуточные итоги: SUBTOTAL и AGGREGATE.

use super::Row;
use super::statistics::{percentile_value, spread};
use crate::address::{Area, CellKey};
use crate::eval::Call;
use crate::numeric::sum;
use crate::syntax::Expr;
use crate::value::{ErrorKind, Value};

type Output = Result<Value, ErrorKind>;

pub(super) const TABLE: &[Row] = &[
    ("SUBTOTAL", "sr+", |c| {
        let code = c.integer(0)?;
        let (kind, hidden) = if code > 100 {
            (code - 100, true)
        } else {
            (code, false)
        };
        if !(1..=11).contains(&kind) {
            return Err(ErrorKind::Value);
        }
        let skip = Skip {
            hidden,
            errors: false,
            nested: true,
        };
        // Разрушенная ссылка — ошибка и для счёта ячеек.
        for index in 1..c.len() {
            if let Value::Error(kind) = c.raw(index) {
                return Err(*kind);
            }
        }
        let values = collect(c, 1, c.len(), skip)?;
        total(kind, values)
    }),
    ("AGGREGATE", "ssrr*", |c| {
        let kind = c.integer(0)?;
        let options = c.integer(1)?;
        if !(1..=19).contains(&kind) || !(0..=7).contains(&options) {
            return Err(ErrorKind::Value);
        }
        let skip = Skip {
            hidden: matches!(options, 1 | 3 | 5 | 7),
            errors: matches!(options, 2 | 3 | 6 | 7),
            nested: options < 4,
        };
        if kind < 14 {
            let values = collect(c, 2, c.len(), skip)?;
            return total(kind, values);
        }
        if c.is_missing(3) {
            return Err(ErrorKind::Value);
        }
        let mut numbers = numeric(collect(c, 2, 3, skip)?)?;
        let k = c.number(3)?;
        numbers.sort_by(f64::total_cmp);
        if numbers.is_empty() {
            return Err(ErrorKind::Num);
        }
        match kind {
            14 | 15 => {
                let position = k.ceil();
                if position < 1.0 || position > numbers.len() as f64 {
                    return Err(ErrorKind::Num);
                }
                let index = position as usize - 1;
                let index = if kind == 14 {
                    numbers.len() - 1 - index
                } else {
                    index
                };
                Ok(Value::Number(numbers[index]))
            }
            16 => percentile_value(&numbers, k, false),
            17 => percentile_value(&numbers, k.trunc() / 4.0, false),
            18 => percentile_value(&numbers, k, true),
            _ => percentile_value(&numbers, k.trunc() / 4.0, true),
        }
    }),
];

#[derive(Debug, Clone, Copy)]
struct Skip {
    hidden: bool,
    errors: bool,
    /// Вложенные итоги не складываются второй раз.
    nested: bool,
}

fn is_subtotal(call: &Call<'_, '_>, key: CellKey) -> bool {
    let Some(formula) = call.evaluator.book.formula(key) else {
        return false;
    };
    let mut found = false;
    formula.expr.visit(&mut |node| {
        found |= matches!(node, Expr::Call(name, _) if name == "SUBTOTAL" || name == "AGGREGATE");
    });
    found
}

fn collect(
    call: &mut Call<'_, '_>,
    from: usize,
    to: usize,
    skip: Skip,
) -> Result<Vec<Value>, ErrorKind> {
    let mut output = Vec::new();
    for index in from..to {
        let Value::Reference(areas) = call.raw(index).clone() else {
            // AGGREGATE принимает массив только в форме с параметром k.
            call.visit(index, |value, _| {
                if !(skip.errors && value.is_error()) {
                    output.push(value.clone());
                }
                Ok(())
            })?;
            continue;
        };
        for area in areas.iter() {
            visible(call, *area, skip, &mut output);
        }
    }
    Ok(output)
}

fn visible(call: &mut Call<'_, '_>, area: Area, skip: Skip, output: &mut Vec<Value>) {
    let mut cells = Vec::new();
    call.evaluator.for_each(area, |cell, value| {
        cells.push((cell, value.clone()));
        true
    });
    let book = call.evaluator.book;
    let Some(sheet) = book.sheet(area.sheet) else {
        return;
    };
    // Пока на листе действует фильтр, Excel не различает, чем скрыта строка:
    // в итог не входит ни одна скрытая строка листа.
    let has_filter = !sheet.filtered_rows.is_empty()
        || book
            .tables()
            .iter()
            .any(|own| own.sheet == area.sheet && own.is_filtered);
    output.extend(
        cells
            .into_iter()
            .filter(|(cell, value)| {
                let is_hidden = sheet.hidden_rows.contains(&cell.row);
                let filtered = sheet.filtered_rows.contains(&cell.row);
                let hidden = is_hidden && (skip.hidden || has_filter);
                let nested = skip.nested && is_subtotal(call, CellKey::new(area.sheet, *cell));
                !(filtered || hidden || nested || (skip.errors && value.is_error()))
            })
            .map(|(_, value)| value),
    );
}

fn numeric(values: Vec<Value>) -> Result<Vec<f64>, ErrorKind> {
    let mut output = Vec::with_capacity(values.len());
    for value in values {
        match value {
            Value::Number(number) => output.push(number),
            Value::Error(kind) => return Err(kind),
            _ => {}
        }
    }
    Ok(output)
}

fn total(kind: i64, values: Vec<Value>) -> Output {
    match kind {
        2 => {
            let count = values
                .iter()
                .filter(|value| matches!(value, Value::Number(_)))
                .count();
            return Ok(Value::Number(count as f64));
        }
        3 => {
            return Ok(Value::Number(
                values.iter().filter(|v| !v.is_blank()).count() as f64,
            ));
        }
        _ => {}
    }
    let mut numbers = numeric(values)?;
    let count = numbers.len() as f64;
    Ok(match kind {
        1 if numbers.is_empty() => return Err(ErrorKind::Div0),
        1 => Value::number(sum(numbers) / count),
        4 => Value::number(numbers.into_iter().reduce(f64::max).unwrap_or(0.0)),
        5 => Value::number(numbers.into_iter().reduce(f64::min).unwrap_or(0.0)),
        6 => Value::number(if numbers.is_empty() {
            0.0
        } else {
            numbers.iter().product()
        }),
        7 => return spread(numbers, true, true),
        8 => return spread(numbers, false, true),
        9 => Value::number(sum(numbers)),
        10 => return spread(numbers, true, false),
        11 => return spread(numbers, false, false),
        12 => {
            numbers.sort_by(f64::total_cmp);
            if numbers.is_empty() {
                return Err(ErrorKind::Num);
            }
            return percentile_value(&numbers, 0.5, false);
        }
        _ => return super::statistics::most_common(&numbers),
    })
}
