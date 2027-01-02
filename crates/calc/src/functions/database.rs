//! Функции баз данных: отбор записей по таблице условий.

use ro_i18n::Language;

use super::Row;
use super::criteria::Criterion;
use super::statistics::spread;
use crate::address::{Cell, CellKey};
use crate::coerce;
use crate::eval::Call;
use crate::numeric::sum;
use crate::syntax::offset_references;
use crate::value::{Array, ErrorKind, Value};

pub(super) const TABLE: &[Row] = &[
    ("DSUM", "rsr", |c| Ok(Value::number(sum(numbers(c)?)))),
    ("DPRODUCT", "rsr", |c| {
        let numbers = numbers(c)?;
        Ok(Value::number(if numbers.is_empty() {
            0.0
        } else {
            numbers.iter().product()
        }))
    }),
    ("DAVERAGE", "rsr", |c| {
        let numbers = numbers(c)?;
        if numbers.is_empty() {
            return Err(ErrorKind::Div0);
        }
        Ok(Value::number(
            sum(numbers.iter().copied()) / numbers.len() as f64,
        ))
    }),
    ("DMAX", "rsr", |c| {
        Ok(Value::number(
            numbers(c)?.into_iter().reduce(f64::max).unwrap_or(0.0),
        ))
    }),
    ("DMIN", "rsr", |c| {
        Ok(Value::number(
            numbers(c)?.into_iter().reduce(f64::min).unwrap_or(0.0),
        ))
    }),
    ("DCOUNT", "rsr", |c| {
        let values = selected(c)?;
        Ok(Value::Number(
            values
                .iter()
                .filter(|v| matches!(v, Value::Number(_)))
                .count() as f64,
        ))
    }),
    ("DCOUNTA", "rsr", |c| {
        let values = selected(c)?;
        Ok(Value::Number(
            values.iter().filter(|value| !value.is_blank()).count() as f64,
        ))
    }),
    ("DGET", "rsr", |c| {
        let mut values = selected(c)?;
        // Записи с пустым полем Excel не считает найденными.
        values.retain(|value| !value.is_blank());
        match values.len() {
            0 => Err(ErrorKind::Value),
            1 => Ok(values.remove(0)),
            _ => Err(ErrorKind::Num),
        }
    }),
    ("DVAR", "rsr", |c| spread(numbers(c)?, true, false)),
    ("DVARP", "rsr", |c| spread(numbers(c)?, false, false)),
    ("DSTDEV", "rsr", |c| spread(numbers(c)?, true, true)),
    ("DSTDEVP", "rsr", |c| spread(numbers(c)?, false, true)),
];

/// Столбец по заголовку. Число и его запись текстом — один заголовок.
fn header(array: &Array, name: &Value, language: Language) -> Option<usize> {
    let text = |value: &Value| match value {
        Value::Text(_) | Value::Number(_) | Value::Bool(_) => coerce::to_text(value, language).ok(),
        _ => None,
    };
    let name = text(name)?;
    let mut titles = array.row_slice(0).iter();
    titles.position(|own| text(own).is_some_and(|own| coerce::same_text(own.trim(), name.trim())))
}

/// Текст без оператора в таблице условий означает «начинается с».
fn criterion(value: &Value, call: &Call<'_, '_>) -> Criterion {
    if let Value::Text(text) = value
        && let Some(word) = text.strip_prefix('=')
        && coerce::parse_bool(word, call.language()).is_some()
    {
        // Здесь `=TRUE` — искомый текст, логическое значение ему не равно.
        return Criterion::parse(&Value::from(format!("=~{word}")), call.language());
    }
    if let Value::Text(text) = value
        && !text.starts_with(['=', '<', '>'])
        && coerce::parse_number(text, call.language()).is_none()
    {
        return Criterion::parse(&Value::from(format!("{text}*")), call.language());
    }
    Criterion::parse(value, call.language())
}

/// Одно условие строки: по полю или вычисляемое.
enum Test {
    Field(usize, Criterion),
    Computed(CellKey),
    /// Значение под заголовком, которого нет в данных.
    Constant(bool),
}

/// Значения поля в подходящих записях. Без поля возвращает по единице на запись.
fn selected(call: &mut Call<'_, '_>) -> Result<Vec<Value>, ErrorKind> {
    let data = call.array(0)?;
    let source = call.area(0).ok();
    let field = match call.value(1) {
        Value::Missing => None,
        Value::Error(kind) => return Err(kind),
        name @ Value::Text(_) => {
            Some(header(&data, &name, call.language()).ok_or(ErrorKind::Value)?)
        }
        _ => {
            let index = call.integer(1)?;
            if index < 1 || index as usize > data.columns() {
                return Err(ErrorKind::Value);
            }
            Some(index as usize - 1)
        }
    };
    let area = call.area(2)?;
    let conditions = call.array(2)?;
    if data.rows() < 2 || conditions.rows() < 2 {
        return Err(ErrorKind::Value);
    }
    let mut alternatives: Vec<Vec<Test>> = Vec::new();
    for row in 1..conditions.rows() {
        let mut tests = Vec::new();
        for column in 0..conditions.columns() {
            let value = conditions.get(row, column);
            let start = area.range.start;
            let cell = Cell::new(start.row + row as u32, start.column + column as u32);
            let key = CellKey::new(area.sheet, cell);
            let title = conditions.get(0, column);
            if title.is_error() && !value.is_blank() {
                return Err(ErrorKind::Value);
            }
            match header(&data, title, call.language()) {
                Some(index) if !value.is_blank() => {
                    tests.push(Test::Field(index, criterion(value, call)))
                }
                // Заголовок, которого нет в данных, означает условие-формулу.
                None if call.evaluator.book.formula(key).is_some() => {
                    tests.push(Test::Computed(key))
                }
                // Готовое значение Excel понимает как уже вычисленный ответ.
                None if !title.is_blank() && !value.is_blank() => {
                    let is_true = match value {
                        Value::Bool(own) => *own,
                        Value::Number(own) => *own != 0.0,
                        _ => false,
                    };
                    tests.push(Test::Constant(is_true));
                }
                _ => {}
            }
        }
        alternatives.push(tests);
    }
    let mut output = Vec::new();
    for row in 1..data.rows() {
        let mut accepted = false;
        for tests in &alternatives {
            let mut fits = true;
            for test in tests {
                fits = match test {
                    Test::Field(column, criterion) => criterion.matches(data.get(row, *column)),
                    Test::Computed(key) => computed(call, *key, row, source.is_some())?,
                    Test::Constant(is_true) => *is_true,
                };
                if !fits {
                    break;
                }
            }
            if fits {
                accepted = true;
                break;
            }
        }
        if accepted {
            output.push(field.map_or(Value::Number(1.0), |column| data.get(row, column).clone()));
        }
    }
    Ok(output)
}

/// Формула условия написана для первой записи и сдвигается вниз вместе с ней.
fn computed(
    call: &mut Call<'_, '_>,
    key: CellKey,
    row: usize,
    shifts: bool,
) -> Result<bool, ErrorKind> {
    let Some(formula) = call.evaluator.book.formula(key) else {
        return Ok(true);
    };
    let delta = if shifts { row as i64 - 1 } else { 0 };
    let expr = offset_references((*formula.expr).clone(), delta, 0);
    let value = call.evaluator.evaluate_reference(&expr);
    let value = call.evaluator.first_cell(value);
    coerce::to_bool(&value, call.language())
}

fn numbers(call: &mut Call<'_, '_>) -> Result<Vec<f64>, ErrorKind> {
    if call.is_missing(1) {
        return Err(ErrorKind::Value);
    }
    let mut output = Vec::new();
    for value in selected(call)? {
        match value {
            Value::Number(number) => output.push(number),
            Value::Error(kind) => return Err(kind),
            _ => {}
        }
    }
    Ok(output)
}
