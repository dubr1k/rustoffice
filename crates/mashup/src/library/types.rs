//! Функции `Type.*`: состав записей и таблиц, сигнатуры функций, ключи.

use std::sync::Arc;

use super::{Arguments, Row, names_of, option, values_of, wrong_type};
use crate::eval::Eval;
use crate::fault::Fault;
use crate::kind::{Base, Detail, Key, Kind, Parts};
use crate::table::{Names, Table};
use crate::value::{Cell, Function, Record, Value};

/// Уточнения типа для источника данных. Сами вычисления их не читают.
const FACETS: [&str; 9] = [
    "NumericPrecisionBase",
    "NumericPrecision",
    "NumericScale",
    "DateTimePrecision",
    "MaxLength",
    "IsVariableLength",
    "NativeTypeName",
    "NativeDefaultExpression",
    "NativeExpression",
];

pub(super) const TABLE: &[Row] = &[
    ("Type.AddTableKey", 3, 3, |_, a| {
        let kind = table(a, 0)?;
        let key = key(kind, a.at(1), a.flag(2, false)?)?;
        Ok(Value::Type(kind.clone().detailed(|own| own.keys.push(key))))
    }),
    ("Type.ClosedRecord", 1, 1, |_, a| {
        let kind = of(a, 0, Base::Record)?.clone();
        Ok(Value::Type(Kind {
            parts: Some(kind.parts.clone().unwrap_or_default()),
            ..kind.detailed(|own| own.is_open = false)
        }))
    }),
    ("Type.Facets", 1, 1, |_, a| {
        let known = a.kind(0)?.detail().facets;
        let fields = FACETS.iter().map(|name| {
            let own = known.iter().find(|(own, _)| own == name);
            (*name, own.map_or(Value::Null, |(_, value)| value.clone()))
        });
        record(fields)
    }),
    ("Type.ForFunction", 2, 2, |_, a| {
        let Some(Value::Type(result)) = option(a.at(0), "ReturnType")? else {
            return Err(incomplete("ReturnType"));
        };
        let Some(Value::Record(own)) = option(a.at(0), "Parameters")? else {
            return Err(incomplete("Parameters"));
        };
        let mut parts = Vec::new();
        for (name, cell) in own.fields() {
            match cell.clone()? {
                Value::Type(kind) => parts.push((name.clone(), kind)),
                other => return Err(wrong_type(&other, "type")),
            }
        }
        let (least, count) = (a.count(1)?, parts.len());
        Ok(Value::Type(function(
            parts,
            (least.min(count)..count).collect(),
            result.clone(),
        )))
    }),
    ("Type.ForRecord", 2, 2, |_, a| {
        let (mut parts, mut optional) = (Vec::new(), Vec::new());
        for (at, (name, cell)) in a.record(0)?.fields().enumerate() {
            let own = cell.clone()?;
            match option(&own, "Type")? {
                Some(Value::Type(kind)) => parts.push((name.clone(), kind.clone())),
                _ => return Err(incomplete("Type")),
            }
            if matches!(option(&own, "Optional")?, Some(Value::Logical(true))) {
                optional.push(at);
            }
        }
        let is_open = a.flag(1, false)?;
        let kind = Kind {
            parts: Some(parts.into()),
            ..Kind::new(Base::Record)
        };
        Ok(Value::Type(kind.detailed(|own| {
            own.optional = optional;
            own.is_open = is_open;
        })))
    }),
    ("Type.FunctionParameters", 1, 1, |_, a| {
        let parts = of(a, 0, Base::Function)?.parts.clone().unwrap_or_default();
        let fields = parts.iter().cloned();
        let fields = fields.map(|(name, kind)| (name, Ok(Value::Type(kind))));
        Ok(Value::Record(Record::new(fields.collect())?))
    }),
    ("Type.FunctionRequiredParameters", 1, 1, |_, a| {
        let kind = of(a, 0, Base::Function)?;
        let count = kind.parts.as_ref().map_or(0, |own| own.len());
        let least = count.saturating_sub(kind.detail().optional.len());
        Ok(Value::Number(least as f64))
    }),
    ("Type.FunctionReturn", 1, 1, |_, a| {
        let result = of(a, 0, Base::Function)?.detail().result;
        Ok(Value::Type(result.unwrap_or(Kind::ANY)))
    }),
    ("Type.Is", 2, 2, |_, a| {
        let (own, wanted) = (a.kind(0)?, a.kind(1)?);
        let fits = matches!(wanted.base, Base::Any) || own.name() == wanted.name();
        Ok(Value::Logical(
            fits && (wanted.is_nullable || !own.is_nullable),
        ))
    }),
    ("Type.IsNullable", 1, 1, |_, a| {
        Ok(Value::Logical(a.kind(0)?.is_nullable))
    }),
    ("Type.IsOpenRecord", 1, 1, |_, a| {
        let kind = of(a, 0, Base::Record)?;
        // `type record` допускает любые поля.
        Ok(Value::Logical(
            kind.parts.is_none() || kind.detail().is_open,
        ))
    }),
    ("Type.ListItem", 1, 1, |_, a| {
        let item = a
            .kind(0)?
            .parts
            .as_ref()
            .and_then(|own| own.first().cloned());
        Ok(Value::Type(item.map_or(Kind::ANY, |(_, kind)| kind)))
    }),
    ("Type.NonNullable", 1, 1, |_, a| {
        let mut kind = a.kind(0)?.clone();
        kind.is_nullable = false;
        if kind.base == Base::Any {
            kind.base = Base::AnyNonNull;
        }
        Ok(Value::Type(kind))
    }),
    ("Type.OpenRecord", 1, 1, |_, a| {
        let kind = of(a, 0, Base::Record)?.clone();
        Ok(Value::Type(Kind {
            parts: Some(kind.parts.clone().unwrap_or_default()),
            ..kind.detailed(|own| own.is_open = true)
        }))
    }),
    ("Type.RecordFields", 1, 1, |_, a| {
        let kind = of(a, 0, Base::Record)?;
        let optional = kind.detail().optional;
        let parts = kind.parts.clone().unwrap_or_default();
        let mut fields = Vec::with_capacity(parts.len());
        for (at, (name, own)) in parts.iter().enumerate() {
            let field = record([
                ("Type", Value::Type(own.clone())),
                ("Optional", Value::Logical(optional.contains(&at))),
            ]);
            fields.push((name.clone(), field));
        }
        Ok(Value::Record(Record::new(fields)?))
    }),
    ("Type.ReplaceFacets", 2, 2, |_, a| {
        let mut facets = Vec::new();
        for (name, cell) in a.record(1)?.fields() {
            let Some(name) = FACETS.iter().find(|own| **own == &**name) else {
                return Err(Fault::expression(
                    format!("у типа нет уточнения {name}"),
                    format!("the facet {name} is unknown"),
                ));
            };
            let value = cell.clone()?;
            if !value.is_null() {
                facets.push((*name, value));
            }
        }
        let kind = a.kind(0)?.clone();
        Ok(Value::Type(kind.detailed(|own| own.facets = facets)))
    }),
    ("Type.ReplaceTableKeys", 2, 2, |_, a| {
        let kind = table(a, 0)?;
        let mut keys = Vec::new();
        for own in values_of(a.list(1)?)? {
            let columns = option(&own, "Columns")?.ok_or_else(|| incomplete("Columns"))?;
            let is_primary = matches!(option(&own, "Primary")?, Some(Value::Logical(true)));
            keys.push(key(kind, columns, is_primary)?);
        }
        Ok(Value::Type(kind.clone().detailed(|own| own.keys = keys)))
    }),
    ("Type.ReplaceTablePartitionKey", 2, 2, |_, a| {
        let kind = table(a, 0)?;
        let partition = match a.at(1) {
            Value::Null => None,
            names => Some(key(kind, names, false)?.columns),
        };
        Ok(Value::Type(
            kind.clone().detailed(|own| own.partition = partition),
        ))
    }),
    ("Type.TableColumn", 2, 2, |_, a| {
        let name = a.text(1)?;
        let parts = a.kind(0)?.parts.clone().unwrap_or_default();
        let found = parts.iter().find(|(own, _)| own == name);
        found
            .map(|(_, kind)| Value::Type(kind.clone()))
            .ok_or_else(|| no_column(name))
    }),
    ("Type.TableKeys", 1, 1, |_, a| {
        let keys = table(a, 0)?.detail().keys;
        let keys = keys.into_iter().map(|own| {
            record([
                ("Columns", names(&own.columns)),
                ("Primary", Value::Logical(own.is_primary)),
            ])
        });
        Ok(Value::List(keys.collect()))
    }),
    ("Type.TablePartitionKey", 1, 1, |_, a| {
        let partition = table(a, 0)?.detail().partition;
        Ok(partition.map_or(Value::Null, |own| names(&own)))
    }),
    ("Type.TableRow", 1, 1, |_, a| {
        Ok(Value::Type(Kind {
            parts: table(a, 0)?.parts.clone(),
            ..Kind::new(Base::Record)
        }))
    }),
    ("Type.TableSchema", 1, 1, |e, a| {
        let parts = a.kind(0)?.parts.clone().unwrap_or_default();
        let (names, kinds): (Vec<_>, Vec<_>) = parts.iter().cloned().unzip();
        let table = Table::typed(Names::new(names)?, kinds.into(), Vec::new());
        let schema = super::find("Table.Schema").unwrap_or_default();
        e.call(&schema, &[Value::Table(table)])
    }),
    ("Type.Union", 1, 1, |_, a| {
        let mut output: Option<Kind> = None;
        for value in values_of(a.list(0)?)? {
            let Value::Type(kind) = value else {
                return Err(wrong_type(&value, "type"));
            };
            output = Some(match output {
                None => kind,
                Some(own) if own == kind => own,
                Some(own) if own.name() == kind.name() => {
                    let is_nullable = own.is_nullable || kind.is_nullable;
                    let mut plain = Kind::named(own.name()).unwrap_or(Kind::ANY);
                    plain.is_nullable |= is_nullable;
                    plain
                }
                Some(_) => Kind::ANY,
            });
        }
        Ok(Value::Type(output.unwrap_or(Kind::new(Base::None))))
    }),
    ("Value.Type", 1, 1, |e, a| {
        Ok(Value::Type(match a.at(0) {
            Value::Table(table) => {
                let names = table.names.list().iter().cloned();
                let parts: Parts = names.zip(table.kinds.iter().cloned()).collect();
                Kind {
                    parts: Some(parts),
                    ..Kind::new(Base::Table)
                }
            }
            Value::Function(own) => signature(e, own)?,
            other => Kind::named(other.type_name()).unwrap_or(Kind::ANY),
        }))
    }),
];

/// Тип функции: у написанной в запросе он известен весь, у встроенной — только
/// число аргументов.
fn signature(eval: &mut Eval<'_>, own: &Function) -> Result<Kind, Fault> {
    let (least, most) = match own {
        Function::Closure(lambda, env) => return eval.signature(lambda, env),
        Function::Native(own) => (own.least, own.most),
        Function::Bound(least, most, _) => (*least, *most),
        Function::Format(_) => (1, 1),
    };
    let most = if most == super::ANY { least } else { most };
    let parts = (1..=most).map(|at| (format!("argument{at}").into(), Kind::ANY));
    Ok(function(
        parts.collect(),
        (least..most).collect(),
        Kind::ANY,
    ))
}

pub(crate) fn function(parts: Vec<(Arc<str>, Kind)>, optional: Vec<usize>, result: Kind) -> Kind {
    let kind = Kind {
        parts: Some(parts.into()),
        ..Kind::new(Base::Function)
    };
    kind.detailed(|own: &mut Detail| {
        own.optional = optional;
        own.result = Some(result);
    })
}

fn of(a: &[Value], at: usize, base: Base) -> Result<&Kind, Fault> {
    let kind = a.kind(at)?;
    if kind.base == base {
        return Ok(kind);
    }
    let wanted = Kind::new(base).name();
    Err(Fault::expression(
        format!("нужен тип {wanted}, получен {}", kind.name()),
        format!("expected a {wanted} type, got {}", kind.name()),
    ))
}

fn table(a: &[Value], at: usize) -> Result<&Kind, Fault> {
    of(a, at, Base::Table)
}

fn key(kind: &Kind, columns: &Value, is_primary: bool) -> Result<Key, Fault> {
    let columns = names_of(columns)?;
    let parts = kind.parts.clone().unwrap_or_default();
    for name in &columns {
        if !parts.iter().any(|(own, _)| own == name) {
            return Err(no_column(name));
        }
    }
    Ok(Key {
        columns,
        is_primary,
    })
}

fn names(own: &[Arc<str>]) -> Value {
    Value::list(own.iter().cloned().map(Value::Text))
}

fn record<'n>(fields: impl IntoIterator<Item = (&'n str, Value)>) -> Cell {
    let fields = fields.into_iter();
    let fields = fields.map(|(name, value)| (Arc::from(name), Ok(value)));
    Ok(Value::Record(Record::new(fields.collect())?))
}

fn no_column(name: &str) -> Fault {
    Fault::expression(
        format!("столбец {name} не найден"),
        format!("the column {name} wasn't found"),
    )
}

fn incomplete(name: &str) -> Fault {
    Fault::expression(
        format!("в описании типа нет поля {name}"),
        format!("the type description has no field {name}"),
    )
}
