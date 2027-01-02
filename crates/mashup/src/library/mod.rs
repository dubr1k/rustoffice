//! Библиотека функций M. Каждый модуль отдаёт таблицу «имя, число аргументов,
//! функция», а доступ к аргументам общий.

mod binary;
mod constants;
mod convert;
mod criteria;
mod data;
mod database;
mod dates;
mod formats;
mod functional;
mod json;
mod lists;
mod numbers;
mod odata;
mod records;
mod tables;
mod text;
mod time_text;
mod types;
mod uri;
mod xml;

pub(crate) use formats::Reader;
pub(crate) use odata::read as read_feed;
pub(crate) use types::function;

use std::collections::HashMap;
use std::sync::{Arc, LazyLock};

use crate::culture::Culture;
use crate::eval::Eval;
use crate::fault::Fault;
use crate::kind::Kind;
use crate::table::Table;
use crate::value::{Cell, Function, Native, NativeFunction, Record, Value};

/// Имя, меньшее и большее число аргументов, функция.
type Row = (&'static str, usize, usize, Native);

const ANY: usize = usize::MAX;

static LIBRARY: LazyLock<HashMap<&'static str, Value>> = LazyLock::new(|| {
    let groups = [
        binary::TABLE,
        convert::TABLE,
        data::TABLE,
        database::TABLE,
        dates::TABLE,
        formats::TABLE,
        functional::TABLE,
        lists::TABLE,
        numbers::TABLE,
        odata::TABLE,
        records::TABLE,
        tables::columns::TABLE,
        tables::fuzzy::TABLE,
        tables::join::TABLE,
        tables::rows::TABLE,
        tables::shape::TABLE,
        text::TABLE,
        types::TABLE,
        uri::TABLE,
        xml::TABLE,
    ];
    let functions = groups
        .into_iter()
        .flatten()
        .map(|(name, least, most, call)| {
            let function = NativeFunction {
                name,
                least: *least,
                most: *most,
                call: *call,
            };
            (*name, Value::Function(Function::Native(function)))
        });
    functions.chain(constants::all()).collect()
});

pub(crate) fn find(name: &str) -> Option<Value> {
    LIBRARY.get(name).cloned()
}

/// Запись `#shared` со всей библиотекой.
pub(crate) fn all() -> Cell {
    let mut fields: Vec<(Arc<str>, Cell)> = LIBRARY
        .iter()
        .map(|(name, value)| (Arc::from(*name), Ok(value.clone())))
        .collect();
    fields.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(Value::Record(Record::new(fields)?))
}

/// Имена функций и постоянных для подсказок и проверки охвата.
pub fn names() -> Vec<&'static str> {
    let mut names: Vec<_> = LIBRARY.keys().copied().collect();
    // Это имя вычислитель отвечает сам: оно зависит от языка книги.
    names.push("Culture.Current");
    names.sort_unstable();
    names
}

/// Доступ к аргументам с проверкой типа.
trait Arguments {
    fn at(&self, at: usize) -> &Value;
    fn text(&self, at: usize) -> Result<&Arc<str>, Fault>;
    fn number(&self, at: usize) -> Result<f64, Fault>;
    fn list(&self, at: usize) -> Result<&Arc<[Cell]>, Fault>;
    fn record(&self, at: usize) -> Result<&Record, Fault>;
    fn table(&self, at: usize) -> Result<&Table, Fault>;
    fn function(&self, at: usize) -> Result<&Value, Fault>;
    fn binary(&self, at: usize) -> Result<&Arc<[u8]>, Fault>;
    fn kind(&self, at: usize) -> Result<&Kind, Fault>;

    fn has(&self, at: usize) -> bool {
        !self.at(at).is_null()
    }

    fn number_or(&self, at: usize, other: f64) -> Result<f64, Fault> {
        if self.has(at) {
            self.number(at)
        } else {
            Ok(other)
        }
    }

    /// Целое без знака: счётчики и смещения.
    fn count(&self, at: usize) -> Result<usize, Fault> {
        let number = self.number(at)?;
        if !(0.0..=9e15).contains(&number) {
            return Err(Fault::expression(
                "счётчик не может быть отрицательным",
                "the count must not be negative",
            ));
        }
        Ok(number as usize)
    }

    fn count_or(&self, at: usize, other: usize) -> Result<usize, Fault> {
        if self.has(at) {
            self.count(at)
        } else {
            Ok(other)
        }
    }

    fn flag(&self, at: usize, other: bool) -> Result<bool, Fault> {
        if self.has(at) {
            crate::eval::logical(self.at(at))
        } else {
            Ok(other)
        }
    }

    fn names(&self, at: usize) -> Result<Vec<Arc<str>>, Fault> {
        names_of(self.at(at))
    }

    fn culture(&self, at: usize, eval: &Eval<'_>) -> Result<&'static Culture, Fault> {
        if self.has(at) {
            Culture::find(self.text(at)?)
        } else {
            Ok(eval.culture)
        }
    }
}

static NULL: Value = Value::Null;

macro_rules! typed {
    ($self:ident, $at:ident, $variant:path, $name:literal) => {
        match $self.at($at) {
            $variant(value) => Ok(value),
            other => Err(wrong_type(other, $name)),
        }
    };
}

impl Arguments for [Value] {
    fn at(&self, at: usize) -> &Value {
        self.get(at).unwrap_or(&NULL)
    }

    fn text(&self, at: usize) -> Result<&Arc<str>, Fault> {
        typed!(self, at, Value::Text, "text")
    }

    fn number(&self, at: usize) -> Result<f64, Fault> {
        typed!(self, at, Value::Number, "number").copied()
    }

    fn list(&self, at: usize) -> Result<&Arc<[Cell]>, Fault> {
        typed!(self, at, Value::List, "list")
    }

    fn record(&self, at: usize) -> Result<&Record, Fault> {
        typed!(self, at, Value::Record, "record")
    }

    fn table(&self, at: usize) -> Result<&Table, Fault> {
        typed!(self, at, Value::Table, "table")
    }

    fn function(&self, at: usize) -> Result<&Value, Fault> {
        match self.at(at) {
            function @ Value::Function(_) => Ok(function),
            other => Err(wrong_type(other, "function")),
        }
    }

    fn binary(&self, at: usize) -> Result<&Arc<[u8]>, Fault> {
        typed!(self, at, Value::Binary, "binary")
    }

    fn kind(&self, at: usize) -> Result<&Kind, Fault> {
        typed!(self, at, Value::Type, "type")
    }
}

fn wrong_type(value: &Value, expected: &str) -> Fault {
    Fault::expression(
        format!(
            "значение типа {} не подходит к типу {expected}",
            value.type_name()
        ),
        format!(
            "we cannot convert a value of type {} to type {expected}",
            value.type_name()
        ),
    )
}

/// Одно имя или список имён.
fn names_of(value: &Value) -> Result<Vec<Arc<str>>, Fault> {
    match value {
        Value::Text(name) => Ok(vec![name.clone()]),
        Value::List(items) => items
            .iter()
            .map(|item| match item.clone()? {
                Value::Text(name) => Ok(name),
                other => Err(wrong_type(&other, "text")),
            })
            .collect(),
        other => Err(wrong_type(other, "list")),
    }
}

/// Список значений. Ошибка в элементе становится общей.
fn values_of(items: &[Cell]) -> Result<Vec<Value>, Fault> {
    items.iter().cloned().collect()
}

/// `{{a, b}, {c, d}}` или одна пара `{a, b}`.
fn pairs_of(value: &Value) -> Result<Vec<Vec<Value>>, Fault> {
    let Value::List(items) = value else {
        return Err(wrong_type(value, "list"));
    };
    let items = values_of(items)?;
    if items.iter().all(|item| matches!(item, Value::List(_))) {
        return items
            .iter()
            .map(|item| match item {
                Value::List(pair) => values_of(pair),
                other => Err(wrong_type(other, "list")),
            })
            .collect();
    }
    Ok(vec![items])
}

/// Сколько аргументов функция требует.
fn arity(function: &Value) -> usize {
    match function {
        Value::Function(Function::Closure(lambda, _)) => lambda
            .parameters
            .iter()
            .filter(|own| !own.is_optional)
            .count(),
        Value::Function(Function::Native(native)) => native.least,
        Value::Function(Function::Bound(least, ..)) => *least,
        Value::Function(Function::Format(_)) => 1,
        _ => 0,
    }
}

fn bound(
    least: usize,
    most: usize,
    call: impl Fn(&mut Eval<'_>, &[Value]) -> Cell + Send + Sync + 'static,
) -> Value {
    Value::Function(Function::Bound(least, most, Arc::new(call)))
}

/// Поле записи параметров, если оно задано.
fn option<'v>(options: &'v Value, name: &str) -> Result<Option<&'v Value>, Fault> {
    match options {
        Value::Record(record) => match record.get(name) {
            Some(Ok(Value::Null)) | None => Ok(None),
            Some(Ok(value)) => Ok(Some(value)),
            Some(Err(fault)) => Err(fault.clone()),
        },
        _ => Ok(None),
    }
}

/// Режим для недостающего поля: ошибка, пропуск, `null`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Missing {
    Error,
    Ignore,
    UseNull,
}

fn missing(arguments: &[Value], at: usize) -> Result<Missing, Fault> {
    Ok(match arguments.number_or(at, 0.0)? as i64 {
        1 => Missing::Ignore,
        2 => Missing::UseNull,
        _ => Missing::Error,
    })
}
