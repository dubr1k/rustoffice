use std::cmp::Ordering;

use super::Eval;
use crate::fault::Fault;
use crate::moment::{self, TICKS_PER_DAY};
use crate::syntax::{Binary, Unary};
use crate::table::{Names, Table};
use crate::value::{Cell, Record, Value};

pub(super) fn unary(operator: Unary, value: &Value) -> Cell {
    Ok(match (operator, value) {
        (_, Value::Null) => Value::Null,
        (Unary::Not, Value::Logical(value)) => Value::Logical(!value),
        (Unary::Minus, Value::Number(value)) => Value::Number(-value),
        (Unary::Minus, Value::Duration(ticks)) => Value::Duration(-ticks),
        (Unary::Plus, Value::Number(_) | Value::Duration(_)) => value.clone(),
        _ => {
            let sign = match operator {
                Unary::Plus => "+",
                Unary::Minus => "-",
                Unary::Not => "not",
            };
            return Err(Fault::expression(
                format!("операция {sign} не подходит к типу {}", value.type_name()),
                format!(
                    "we cannot apply operator {sign} to type {}",
                    value.type_name()
                ),
            ));
        }
    })
}

pub(super) fn binary(operator: Binary, left: &Value, right: &Value, eval: &mut Eval<'_>) -> Cell {
    match operator {
        Binary::Equal => Ok(Value::Logical(left.equals(right)?)),
        Binary::NotEqual => Ok(Value::Logical(!left.equals(right)?)),
        Binary::Less | Binary::LessEqual | Binary::Greater | Binary::GreaterEqual => {
            ordered(operator, left, right)
        }
        Binary::Join => join(left, right, eval),
        _ => arithmetic(operator, left, right),
    }
}

/// Сравнение на больше и меньше. `null` с любой стороны даёт `null`.
fn ordered(operator: Binary, left: &Value, right: &Value) -> Cell {
    if left.is_null() || right.is_null() {
        return Ok(Value::Null);
    }
    if let (Value::Number(a), Value::Number(b)) = (left, right)
        && (a.is_nan() || b.is_nan())
    {
        return Ok(Value::Logical(false));
    }
    let is_comparable = !matches!(
        left,
        Value::List(_) | Value::Record(_) | Value::Table(_) | Value::Function(_) | Value::Type(_)
    );
    let order = left
        .compare(right)
        .ok()
        .filter(|_| is_comparable)
        .ok_or_else(|| wrong(operator, left, right))?;
    Ok(Value::Logical(match operator {
        Binary::Less => order == Ordering::Less,
        Binary::LessEqual => order != Ordering::Greater,
        Binary::Greater => order == Ordering::Greater,
        _ => order != Ordering::Less,
    }))
}

fn wrong(operator: Binary, left: &Value, right: &Value) -> Fault {
    let sign = operator.sign();
    Fault::expression(
        format!(
            "операция {sign} не подходит к типам {} и {}",
            left.type_name(),
            right.type_name()
        ),
        format!(
            "we cannot apply operator {sign} to types {} and {}",
            left.type_name(),
            right.type_name()
        ),
    )
}

fn in_calendar(ticks: Option<i64>) -> Result<i64, Fault> {
    ticks
        .filter(|ticks| moment::is_day(ticks.div_euclid(TICKS_PER_DAY)))
        .ok_or_else(|| {
            Fault::expression(
                "дата выходит за пределы 1–9999 годов",
                "the resulting date is out of range",
            )
        })
}

/// Сложение, вычитание, умножение и деление чисел, дат и промежутков.
pub(crate) fn arithmetic(operator: Binary, left: &Value, right: &Value) -> Cell {
    use Binary::{Add, Divide, Multiply, Subtract};
    let signed = |ticks: i64| if operator == Subtract { -ticks } else { ticks };
    Ok(match (operator, left, right) {
        (Add | Subtract | Multiply | Divide, Value::Null, _)
        | (Add | Subtract | Multiply | Divide, _, Value::Null) => Value::Null,
        (_, Value::Number(a), Value::Number(b)) => Value::Number(match operator {
            Add => a + b,
            Subtract => a - b,
            Multiply => a * b,
            _ => a / b,
        }),
        (Add | Subtract, Value::Duration(a), Value::Duration(b)) => Value::Duration(
            a.checked_add(signed(*b))
                .ok_or_else(|| wrong(operator, left, right))?,
        ),
        (Multiply, Value::Duration(ticks), Value::Number(by))
        | (Multiply, Value::Number(by), Value::Duration(ticks)) => {
            Value::Duration((*ticks as f64 * by).round() as i64)
        }
        (Divide, Value::Duration(ticks), Value::Number(by)) => {
            Value::Duration((*ticks as f64 / by).round() as i64)
        }
        (Divide, Value::Duration(a), Value::Duration(b)) => Value::Number(*a as f64 / *b as f64),
        (Add | Subtract, Value::Date(day), Value::Duration(ticks))
        | (Add, Value::Duration(ticks), Value::Date(day)) => {
            let start = i64::from(*day) * TICKS_PER_DAY;
            let moment = in_calendar(start.checked_add(signed(*ticks)))?;
            Value::Date(moment::split_moment(moment).0)
        }
        (Add | Subtract, Value::DateTime(start), Value::Duration(ticks))
        | (Add, Value::Duration(ticks), Value::DateTime(start)) => {
            Value::DateTime(in_calendar(start.checked_add(signed(*ticks)))?)
        }
        (Add | Subtract, Value::DateTimeZone(start, zone), Value::Duration(ticks))
        | (Add, Value::Duration(ticks), Value::DateTimeZone(start, zone)) => {
            Value::DateTimeZone(in_calendar(start.checked_add(signed(*ticks)))?, *zone)
        }
        (Add | Subtract, Value::Time(start), Value::Duration(ticks))
        | (Add, Value::Duration(ticks), Value::Time(start)) => {
            Value::Time((start + signed(*ticks) % TICKS_PER_DAY).rem_euclid(TICKS_PER_DAY))
        }
        (Subtract, Value::Date(a), Value::Date(b)) => {
            Value::Duration(i64::from(a - b) * TICKS_PER_DAY)
        }
        (Subtract, Value::DateTime(a), Value::DateTime(b))
        | (Subtract, Value::Time(a), Value::Time(b)) => Value::Duration(a - b),
        (Subtract, Value::DateTimeZone(a, x), Value::DateTimeZone(b, y)) => {
            Value::Duration(a - b - i64::from(x - y) * moment::TICKS_PER_MINUTE)
        }
        _ => return Err(wrong(operator, left, right)),
    })
}

/// Операция `&`: текст, списки, записи, таблицы, дата со временем.
fn join(left: &Value, right: &Value, eval: &mut Eval<'_>) -> Cell {
    Ok(match (left, right) {
        (Value::Text(a), Value::Text(b)) => {
            eval.spend((a.len() + b.len()) / 64)?;
            Value::text(format!("{a}{b}"))
        }
        (Value::Null, Value::Text(_) | Value::Null) | (Value::Text(_), Value::Null) => Value::Null,
        (Value::List(a), Value::List(b)) => {
            eval.spend(a.len() + b.len())?;
            Value::List(a.iter().chain(b.iter()).cloned().collect())
        }
        (Value::Record(a), Value::Record(b)) => Value::Record(merged(a, b)?),
        (Value::Table(a), Value::Table(b)) => {
            Value::Table(appended(&[a.clone(), b.clone()], eval)?)
        }
        (Value::Date(day), Value::Time(ticks)) => {
            Value::DateTime(i64::from(*day) * TICKS_PER_DAY + ticks)
        }
        (Value::Binary(a), Value::Binary(b)) => {
            Value::Binary(a.iter().chain(b.iter()).copied().collect())
        }
        _ => return Err(wrong(Binary::Join, left, right)),
    })
}

pub(crate) fn merged(a: &Record, b: &Record) -> Result<Record, Fault> {
    let mut fields: Vec<_> = a
        .fields()
        .map(|(name, cell)| (name.clone(), b.get(name).unwrap_or(cell).clone()))
        .collect();
    fields.extend(
        b.fields()
            .filter(|(name, _)| a.get(name).is_none())
            .map(|(name, cell)| (name.clone(), cell.clone())),
    );
    Record::new(fields)
}

/// Строки всех таблиц подряд. Столбцы сопоставляются по именам.
pub(crate) fn appended(tables: &[Table], eval: &mut Eval<'_>) -> Result<Table, Fault> {
    let mut names = Vec::new();
    let mut kinds = Vec::new();
    for table in tables {
        for (name, kind) in table.names.list().iter().zip(table.kinds.iter()) {
            match names.iter().position(|own| own == name) {
                None => {
                    names.push(name.clone());
                    kinds.push(kind.clone());
                }
                Some(at) if kinds[at] != *kind => kinds[at] = crate::kind::Kind::ANY,
                Some(_) => {}
            }
        }
    }
    let names = Names::new(names)?;
    let mut rows = Vec::new();
    for table in tables {
        eval.spend(table.rows.len() * names.len())?;
        if table.names == names {
            rows.extend(table.rows.iter().cloned());
            continue;
        }
        let places: Vec<_> = names
            .list()
            .iter()
            .map(|name| table.names.position(name))
            .collect();
        for row in table.rows.iter() {
            rows.push(
                places
                    .iter()
                    .map(|at| at.map_or(Ok(Value::Null), |at| row[at].clone()))
                    .collect(),
            );
        }
    }
    Ok(Table::typed(names, kinds.into(), rows))
}
