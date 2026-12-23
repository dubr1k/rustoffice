//! Суммы, количество и средние с условиями.

use super::Row;
use crate::coerce;
use crate::eval::Call;
use crate::numeric::Sum;
use crate::value::{ErrorKind, Value};

pub(super) const TABLE: &[Row] = &[
    ("SUM", "r+", sum),
    ("PRODUCT", "r+", product),
    ("AVERAGE", "r+", average),
    ("COUNT", "r+", count),
    ("COUNTA", "r+", count_a),
    ("COUNTBLANK", "r", count_blank),
    ("MIN", "r+", min),
    ("MAX", "r+", max),
];

type Output = Result<Value, ErrorKind>;

fn sum(call: &mut Call<'_, '_>) -> Output {
    let mut total = Sum::default();
    call.visit_numbers(0, |number| total.add(number))?;
    Ok(Value::number(total.value()))
}

fn product(call: &mut Call<'_, '_>) -> Output {
    let numbers = call.numbers(0)?;
    if numbers.is_empty() {
        return Ok(Value::Number(0.0));
    }
    Ok(Value::number(numbers.iter().product()))
}

fn average(call: &mut Call<'_, '_>) -> Output {
    let (mut total, mut count) = (Sum::default(), 0u64);
    call.visit_numbers(0, |number| {
        total.add(number);
        count += 1;
    })?;
    if count == 0 {
        return Err(ErrorKind::Div0);
    }
    Ok(Value::number(total.value() / count as f64))
}

/// COUNT не замечает ошибок и текста, который не похож на число.
fn count(call: &mut Call<'_, '_>) -> Output {
    let language = call.language();
    let mut count = 0u64;
    for index in 0..call.len() {
        call.visit(index, |value, direct| {
            let counted = match value {
                Value::Number(_) => true,
                Value::Error(_) => false,
                other => direct && coerce::to_number(other, language).is_ok(),
            };
            count += u64::from(counted);
            Ok(())
        })?;
    }
    Ok(Value::Number(count as f64))
}

fn count_a(call: &mut Call<'_, '_>) -> Output {
    let mut count = 0u64;
    for index in 0..call.len() {
        call.visit(index, |value, direct| {
            count += u64::from(direct || !value.is_blank());
            Ok(())
        })?;
    }
    Ok(Value::Number(count as f64))
}

fn count_blank(call: &mut Call<'_, '_>) -> Output {
    let area = call.area(0)?;
    let total = f64::from(area.range.rows()) * f64::from(area.range.columns());
    let mut filled = 0u64;
    call.visit(0, |value, _| {
        let empty = match value {
            Value::Text(text) => text.is_empty(),
            other => other.is_blank(),
        };
        filled += u64::from(!empty);
        Ok(())
    })?;
    Ok(Value::Number(total - filled as f64))
}

fn min(call: &mut Call<'_, '_>) -> Output {
    let numbers = call.numbers(0)?;
    Ok(Value::number(
        numbers.into_iter().reduce(f64::min).unwrap_or(0.0),
    ))
}

fn max(call: &mut Call<'_, '_>) -> Output {
    let numbers = call.numbers(0)?;
    Ok(Value::number(
        numbers.into_iter().reduce(f64::max).unwrap_or(0.0),
    ))
}
