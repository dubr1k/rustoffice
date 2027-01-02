use std::sync::Arc;

use super::{Env, Eval};
use crate::fault::Fault;
use crate::kind::{Base, Kind};
use crate::syntax::{FieldType, TypeExpr};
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
        TypeExpr::Record { fields: own, .. } => {
            let parts = fields(eval, own, env)?;
            with_parts(Base::Record, parts)
        }
        TypeExpr::Table(own) => {
            let parts = fields(eval, own, env)?;
            with_parts(Base::Table, parts)
        }
        TypeExpr::Function => Kind::new(Base::Function),
        TypeExpr::Value(inner) => evaluated(&eval.eval(inner, env)?)?,
    })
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
