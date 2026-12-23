//! Значения с полями: ENTITY, FIELDVALUE и FORMATNUMBER.

use std::sync::Arc;

use super::Row;
use crate::coerce;
use crate::eval::Call;
use crate::format::FormatCode;
use crate::rich::{Rich, ValueFormat};
use crate::value::{Array, ErrorKind, Value};

pub(super) const TABLE: &[Row] = &[
    ("ENTITY", "srr(rr)*", entity),
    ("FIELDVALUE", "ss", |c| {
        let name = c.text(1)?;
        match c.value(0) {
            Value::Rich(rich) => rich.field(&name).cloned().ok_or(ErrorKind::Field),
            Value::Error(kind) => Err(kind),
            _ => Err(ErrorKind::Field),
        }
    }),
    ("FORMATNUMBER", "ss?", |c| {
        let (value, rich) = match c.value(0) {
            Value::Error(kind) => return Err(kind),
            Value::Rich(rich) => (rich.plain().clone(), Some(rich)),
            Value::Blank | Value::Missing => (Value::Number(0.0), None),
            other => (other, None),
        };
        // Формат есть только у чисел, остальное возвращается как было.
        if !matches!(value, Value::Number(_)) {
            return Ok(rich.map_or(value, Value::Rich));
        }
        let format = match c.is_missing(1) {
            true => None,
            false => Some(format(c)?),
        };
        let rich = rich.map_or_else(|| Rich::primitive(value), |rich| (*rich).clone());
        Ok(Value::rich(rich.with_format(format)))
    }),
];

fn format(call: &mut Call<'_, '_>) -> Result<ValueFormat, ErrorKind> {
    let code = call.text(1)?;
    let language = call.language();
    let platform = call.evaluator.book.environment.platform;
    let parsed = match code.is_empty() {
        true => FormatCode::parse("", language),
        false => FormatCode::for_text(&code, language, platform).ok_or(ErrorKind::Value)?,
    };
    Ok(ValueFormat::new(&code, parsed))
}

fn entity(call: &mut Call<'_, '_>) -> Result<Value, ErrorKind> {
    let text = call.text(0)?;
    let language = call.language();
    let mut fields: Vec<(Arc<str>, Value)> = Vec::new();
    for index in (1..call.len()).step_by(2) {
        let names = call.array(index)?;
        let values = part(call, index + 1)?;
        if (names.rows(), names.columns()) != (values.rows(), values.columns()) {
            return Err(ErrorKind::Value);
        }
        for (name, value) in names.cells().iter().zip(values.cells()) {
            let name = coerce::to_text(name, language).map_err(|_| ErrorKind::Value)?;
            fields.push((name, value.clone()));
        }
    }
    Ok(Value::rich(Rich::entity(text).with_fields(fields)?))
}

/// Значения полей. Ошибка в поле не портит сущность целиком.
fn part(call: &mut Call<'_, '_>, index: usize) -> Result<Arc<Array>, ErrorKind> {
    match call.raw(index) {
        Value::Error(kind) => Ok(Arc::new(Array::filled(1, 1, Value::Error(*kind)))),
        Value::Missing => Ok(Arc::new(Array::filled(1, 1, Value::Blank))),
        Value::Lambda(_) => Err(ErrorKind::Value),
        _ => call.array(index),
    }
}
