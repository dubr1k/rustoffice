use std::sync::Arc;

use super::{Env, Eval};
use crate::fault::Fault;
use crate::kind::{Base, Kind};
use crate::library::function;
use crate::syntax::{FieldType, Lambda, TypeExpr};
use crate::value::Value;

pub(super) fn kind(eval: &mut Eval<'_>, expr: &TypeExpr, env: &Env) -> Result<Kind, Fault> {
    Ok(match expr {
        TypeExpr::Named(name) => match Kind::named(name) {
            Some(kind) => kind,
            None => evaluated(&eval.name(name, env)?)?,
        },
        TypeExpr::Nullable(inner) => kind(eval, inner, env)?.nullable(),
        TypeExpr::List(item) => {
            let item = kind(eval, item, env)?;
            with_parts(Base::List, vec![("".into(), item)])
        }
        TypeExpr::Record {
            fields: own,
            is_open,
        } => {
            let parts = fields(eval, own, env)?;
            with_parts(Base::Record, parts).detailed(|detail| {
                detail.optional = optional(own);
                detail.is_open = *is_open;
            })
        }
        TypeExpr::Table(own) => {
            let parts = fields(eval, own, env)?;
            with_parts(Base::Table, parts)
        }
        TypeExpr::Function(None) => Kind::new(Base::Function),
        TypeExpr::Function(Some(own)) => {
            let (parameters, result) = &**own;
            let parts = fields(eval, parameters, env)?;
            function(parts, optional(parameters), kind(eval, result, env)?)
        }
        TypeExpr::Value(inner) => evaluated(&eval.eval(inner, env)?)?,
    })
}

/// Тип функции, которая написана в запросе.
pub(super) fn signature(eval: &mut Eval<'_>, lambda: &Lambda, env: &Env) -> Result<Kind, Fault> {
    let mut parts = Vec::with_capacity(lambda.parameters.len());
    let mut optional = Vec::new();
    for (at, own) in lambda.parameters.iter().enumerate() {
        let own_kind = match &own.kind {
            Some(expr) => kind(eval, expr, env)?,
            None => Kind::ANY,
        };
        parts.push((own.name.clone(), own_kind));
        if own.is_optional {
            optional.push(at);
        }
    }
    let result = match &lambda.result {
        Some(expr) => kind(eval, expr, env)?,
        None => Kind::ANY,
    };
    Ok(function(parts, optional, result))
}

/// Номера необязательных полей.
fn optional(fields: &[FieldType]) -> Vec<usize> {
    let fields = fields.iter().enumerate();
    fields
        .filter(|(_, own)| own.is_optional)
        .map(|(at, _)| at)
        .collect()
}

fn with_parts(base: Base, parts: Vec<(Arc<str>, Kind)>) -> Kind {
    Kind {
        parts: Some(parts.into()),
        ..Kind::new(base)
    }
}

fn fields(
    eval: &mut Eval<'_>,
    fields: &[FieldType],
    env: &Env,
) -> Result<Vec<(Arc<str>, Kind)>, Fault> {
    fields
        .iter()
        .map(|field| Ok((field.name.clone(), kind(eval, &field.kind, env)?)))
        .collect()
}

fn evaluated(value: &Value) -> Result<Kind, Fault> {
    match value {
        Value::Type(kind) => Ok(kind.clone()),
        _ => Err(Fault::expression(
            format!("ожидается тип, получено значение {}", value.type_name()),
            format!("expected a type, got a value of type {}", value.type_name()),
        )),
    }
}
