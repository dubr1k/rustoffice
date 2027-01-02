use std::sync::Arc;

use super::{appended, places, schema, table_value};
use crate::eval::{Eval, contained, select_columns};
use crate::fault::Fault;
use crate::kind::{Base, Kind};
use crate::library::convert::convert;
use crate::library::{Arguments, Missing, Row, missing, names_of, pairs_of, values_of, wrong_type};
use crate::table::{Names, Row as Line, Table};
use crate::value::{Cell, Value};

pub(in crate::library) const TABLE: &[Row] = &[
    ("Table.AddColumn", 3, 4, |e, a| {
        let table = a.table(0)?;
        let kind = if a.has(3) {
            a.kind(3)?.clone()
        } else {
            Kind::ANY
        };
        e.spend(table.rows.len())?;
        let mut cells = Vec::with_capacity(table.rows.len());
        for row in table.rows.iter() {
            cells.push(contained(e.call(a.at(2), &[table.record(row)]))?);
        }
        table_value(appended(table, a.text(1)?, kind, cells)?)
    }),
    ("Table.AddIndexColumn", 2, 5, |e, a| {
        let table = a.table(0)?;
        let (start, step) = (a.number_or(2, 0.0)?, a.number_or(3, 1.0)?);
        let kind = if a.has(4) {
            a.kind(4)?.clone()
        } else {
            Kind::new(Base::Number)
        };
        e.spend(table.rows.len())?;
        let cells = (0..table.rows.len())
            .map(|at| Ok(Value::Number(start + step * at as f64)))
            .collect();
        table_value(appended(table, a.text(1)?, kind, cells)?)
    }),
    ("Table.Column", 2, 2, |_, a| {
        crate::eval::field(a.at(0), a.text(1)?, false)
    }),
    ("Table.ColumnCount", 1, 1, |_, a| {
        Ok(Value::Number(a.table(0)?.width() as f64))
    }),
    ("Table.ColumnNames", 1, 1, |_, a| {
        Ok(Value::list(
            a.table(0)?.names.list().iter().cloned().map(Value::Text),
        ))
    }),
    ("Table.ColumnsOfType", 2, 2, |_, a| {
        let table = a.table(0)?;
        let mut wanted = Vec::new();
        for value in values_of(a.list(1)?)? {
            match value {
                Value::Type(kind) => wanted.push((kind.base, kind.is_nullable)),
                other => return Err(wrong_type(&other, "type")),
            }
        }
        Ok(Value::list(
            table
                .names
                .list()
                .iter()
                .zip(table.kinds.iter())
                .filter(|(_, kind)| wanted.iter().any(|(base, _)| *base == kind.base))
                .map(|(name, _)| Value::Text(name.clone())),
        ))
    }),
    ("Table.CombineColumns", 4, 4, |e, a| {
        let table = a.table(0)?;
        let names = a.names(1)?;
        let places = places(table, &names)?;
        let mut cells = Vec::with_capacity(table.rows.len());
        for row in table.rows.iter() {
            let parts = places.iter().map(|at| row[*at].clone()).collect();
            cells.push(contained(e.call(a.at(2), &[Value::List(parts)]))?);
        }
        combined(table, &names, &places, a.text(3)?, cells)
    }),
    ("Table.CombineColumnsToRecord", 3, 4, |_, a| {
        let table = a.table(0)?;
        let names = a.names(2)?;
        let places = places(table, &names)?;
        let part = select_columns(table, &names, false)?;
        let cells = part.rows.iter().map(|row| Ok(part.record(row))).collect();
        combined(table, &names, &places, a.text(1)?, cells)
    }),
    ("Table.DemoteHeaders", 1, 1, |_, a| {
        let table = a.table(0)?;
        let header: Line = table
            .names
            .list()
            .iter()
            .map(|name| Ok(Value::Text(name.clone())))
            .collect();
        let rows = [header].into_iter().chain(table.rows.iter().cloned());
        table_value(Table::new(Names::numbered(table.width()), rows.collect()))
    }),
    ("Table.DuplicateColumn", 3, 4, |_, a| {
        let table = a.table(0)?;
        let at = table.names.require(a.text(1)?)?;
        let cells = table.column(at).cloned().collect();
        let kind = table.kinds[at].clone();
        table_value(appended(table, a.text(2)?, kind, cells)?)
    }),
    ("Table.HasColumns", 2, 2, |_, a| {
        let table = a.table(0)?;
        Ok(Value::Logical(
            a.names(1)?
                .iter()
                .all(|name| table.names.position(name).is_some()),
        ))
    }),
    ("Table.PrefixColumns", 2, 2, |_, a| {
        let prefix = a.text(1)?;
        renamed(a.table(0)?, |name| Ok(format!("{prefix}.{name}").into()))
    }),
    ("Table.PromoteHeaders", 1, 2, promote_headers),
    ("Table.RemoveColumns", 2, 3, |_, a| {
        let table = a.table(0)?;
        let names = a.names(1)?;
        if missing(a, 2)? == Missing::Error {
            places(table, &names)?;
        }
        let left: Vec<_> = table
            .names
            .list()
            .iter()
            .filter(|name| !names.contains(name))
            .cloned()
            .collect();
        table_value(select_columns(table, &left, false)?)
    }),
    ("Table.RenameColumns", 2, 3, |_, a| {
        let table = a.table(0)?;
        let mut names = table.names.list().to_vec();
        for pair in pairs_of(a.at(1))? {
            let (old, new) = (pair.text(0)?, pair.text(1)?);
            match table.names.position(old) {
                Some(at) => names[at] = new.clone(),
                None if missing(a, 2)? == Missing::Error => {
                    table.names.require(old)?;
                }
                None => {}
            }
        }
        table_value(Table::typed(
            Names::new(names)?,
            table.kinds.clone(),
            table.rows.to_vec(),
        ))
    }),
    ("Table.ReorderColumns", 2, 3, |_, a| {
        let table = a.table(0)?;
        let mode = missing(a, 2)?;
        let mut order = Vec::new();
        for name in a.names(1)? {
            match table.names.position(&name) {
                Some(_) => order.push(name),
                None if mode == Missing::Error => {
                    table.names.require(&name)?;
                }
                None => {}
            }
        }
        // Названные столбцы меняются местами между собой, остальные стоят.
        let mut next = order.iter();
        let names: Vec<_> = table
            .names
            .list()
            .iter()
            .map(|name| {
                if order.contains(name) {
                    next.next().unwrap_or(name).clone()
                } else {
                    name.clone()
                }
            })
            .collect();
        table_value(select_columns(table, &names, false)?)
    }),
    ("Table.ReplaceErrorValues", 2, 2, |_, a| {
        let table = a.table(0)?;
        let mut wanted = Vec::new();
        for pair in pairs_of(a.at(1))? {
            wanted.push((table.names.require(pair.text(0)?)?, pair.at(1).clone()));
        }
        changed(table, |at, cell| {
            Ok(match wanted.iter().find(|own| own.0 == at) {
                Some((_, value)) if cell.is_err() => Ok(value.clone()),
                _ => cell.clone(),
            })
        })
    }),
    ("Table.ReplaceValue", 5, 5, |e, a| {
        let table = a.table(0)?;
        let places = places(table, &a.names(4)?)?;
        e.spend(table.rows.len() * table.width())?;
        let mut rows = Vec::with_capacity(table.rows.len());
        for row in table.rows.iter() {
            let record = table.record(row);
            let mut given = |value: &Value| match value {
                Value::Function(_) => e.call(value, std::slice::from_ref(&record)),
                other => Ok(other.clone()),
            };
            let (old, new) = (given(a.at(1)), given(a.at(2)));
            let mut cells = row.to_vec();
            for at in &places {
                if let Ok(cell) = &row[*at] {
                    cells[*at] = match (&old, &new) {
                        (Ok(old), Ok(new)) => {
                            contained(e.call(a.at(3), &[cell.clone(), old.clone(), new.clone()]))?
                        }
                        (Err(fault), _) | (_, Err(fault)) => Err(fault.clone()),
                    };
                }
            }
            rows.push(cells.into());
        }
        table_value(table.with_rows(rows))
    }),
    ("Table.Schema", 1, 1, |_, a| {
        let table = a.table(0)?;
        let names = ["Name", "Position", "TypeName", "Kind", "IsNullable"];
        let names = Names::new(names.iter().map(|own| Arc::from(*own)).collect())?;
        let rows = table
            .names
            .list()
            .iter()
            .zip(table.kinds.iter())
            .enumerate()
            .map(|(at, (name, kind))| {
                Arc::from([
                    Ok(Value::Text(name.clone())),
                    Ok(Value::Number(at as f64)),
                    Ok(Value::text(kind.full_name())),
                    Ok(Value::text(kind.name())),
                    Ok(Value::Logical(kind.is_nullable)),
                ])
            })
            .collect();
        table_value(Table::new(names, rows))
    }),
    ("Table.SelectColumns", 2, 3, |_, a| {
        let table = a.table(0)?;
        let mut names = a.names(1)?;
        let mode = missing(a, 2)?;
        if mode == Missing::Ignore {
            names.retain(|name| table.names.position(name).is_some());
        }
        table_value(select_columns(table, &names, mode == Missing::UseNull)?)
    }),
    ("Table.SplitColumn", 3, 6, split_column),
    ("Table.TransformColumnNames", 2, 3, |e, a| {
        let table = a.table(0)?;
        let mut names: Vec<Arc<str>> = Vec::with_capacity(table.width());
        for name in table.names.list() {
            match e.call(a.at(1), &[Value::Text(name.clone())])? {
                Value::Text(name) => names.push(name),
                other => return Err(wrong_type(&other, "text")),
            }
        }
        table_value(Table::typed(
            Names::new(unique(names))?,
            table.kinds.clone(),
            table.rows.to_vec(),
        ))
    }),
    ("Table.TransformColumnTypes", 2, 3, |e, a| {
        let table = a.table(0)?;
        let culture = match a.at(2) {
            options @ Value::Record(_) => match crate::library::option(options, "Culture")? {
                Some(Value::Text(tag)) => crate::culture::Culture::find(tag)?,
                _ => e.culture,
            },
            _ => a.culture(2, e)?,
        };
        let mut wanted: Vec<Option<Kind>> = vec![None; table.width()];
        for pair in pairs_of(a.at(1))? {
            let at = table.names.require(pair.text(0)?)?;
            wanted[at] = Some(pair.kind(1)?.clone());
        }
        e.spend(table.rows.len() * table.width())?;
        let kinds: Vec<Kind> = wanted
            .iter()
            .zip(table.kinds.iter())
            .map(|(new, old)| new.clone().unwrap_or_else(|| old.clone()))
            .collect();
        let rows = table
            .rows
            .iter()
            .map(|row| {
                row.iter()
                    .zip(&wanted)
                    .map(|(cell, kind)| match (cell, kind) {
                        (Ok(value), Some(kind)) => convert(value, kind.base, culture),
                        _ => cell.clone(),
                    })
                    .collect()
            })
            .collect();
        table_value(Table::typed(table.names.clone(), kinds.into(), rows))
    }),
    ("Table.TransformColumns", 2, 4, transform_columns),
];

/// Меняет ячейки по номеру столбца.
pub(super) fn changed(
    table: &Table,
    mut change: impl FnMut(usize, &Cell) -> Result<Cell, Fault>,
) -> Cell {
    let mut rows = Vec::with_capacity(table.rows.len());
    for row in table.rows.iter() {
        let cells: Result<Vec<Cell>, Fault> = row
            .iter()
            .enumerate()
            .map(|(at, cell)| change(at, cell))
            .collect();
        rows.push(cells?.into());
    }
    table_value(table.with_rows(rows))
}

fn renamed(table: &Table, change: impl Fn(&str) -> Result<Arc<str>, Fault>) -> Cell {
    let names: Result<Vec<_>, _> = table.names.list().iter().map(|name| change(name)).collect();
    table_value(Table::typed(
        Names::new(names?)?,
        table.kinds.clone(),
        table.rows.to_vec(),
    ))
}

/// Повторам добавляется `_1`, `_2`, как при повышении заголовков.
fn unique(names: Vec<Arc<str>>) -> Vec<Arc<str>> {
    let mut output: Vec<Arc<str>> = Vec::with_capacity(names.len());
    for name in names {
        let mut candidate = name.clone();
        let mut count = 0;
        while output.contains(&candidate) {
            count += 1;
            candidate = format!("{name}_{count}").into();
        }
        output.push(candidate);
    }
    output
}

/// Ставит новый столбец на место первого из объединённых.
fn combined(
    table: &Table,
    names: &[Arc<str>],
    places: &[usize],
    name: &Arc<str>,
    cells: Vec<Cell>,
) -> Cell {
    let Some(first) = places.iter().min().copied() else {
        return table_value(appended(table, name, Kind::ANY, cells)?);
    };
    let mut order: Vec<Arc<str>> = Vec::new();
    for (at, own) in table.names.list().iter().enumerate() {
        if at == first {
            order.push(name.clone());
        }
        if !names.contains(own) {
            order.push(own.clone());
        }
    }
    let left: Vec<_> = order.iter().filter(|own| *own != name).cloned().collect();
    let rest = select_columns(table, &left, false)?;
    let whole = appended(&rest, name, Kind::ANY, cells)?;
    table_value(select_columns(&whole, &order, false)?)
}

fn promote_headers(eval: &mut Eval<'_>, a: &[Value]) -> Cell {
    let table = a.table(0)?;
    let options = a.at(1);
    let all = matches!(
        crate::library::option(options, "PromoteAllScalars")?,
        Some(Value::Logical(true))
    );
    let culture = match crate::library::option(options, "Culture")? {
        Some(Value::Text(tag)) => crate::culture::Culture::find(tag)?,
        _ => eval.culture,
    };
    let Some(first) = table.rows.first() else {
        return table_value(table.clone());
    };
    let mut names = Vec::with_capacity(table.width());
    for (at, cell) in first.iter().enumerate() {
        let text = match cell.clone()? {
            Value::Text(text) => text.to_string(),
            Value::Null => String::new(),
            value @ Value::Number(_) => crate::library::convert::to_text(&value, culture)?,
            value if all => crate::library::convert::to_text(&value, culture)?,
            _ => String::new(),
        };
        names.push(if text.is_empty() {
            format!("Column{}", at + 1).into()
        } else {
            text.into()
        });
    }
    table_value(Table::typed(
        Names::new(unique(names))?,
        table.kinds.clone(),
        table.rows[1..].to_vec(),
    ))
}

fn split_column(eval: &mut Eval<'_>, a: &[Value]) -> Cell {
    let table = a.table(0)?;
    let name = a.text(1)?;
    let at = table.names.require(name)?;
    let fill = a.at(4);
    let mut split = Vec::with_capacity(table.rows.len());
    for cell in table.column(at) {
        split.push(match cell {
            Err(fault) => Err(fault.clone()),
            Ok(value) => match contained(eval.call(a.at(2), std::slice::from_ref(value)))? {
                Ok(Value::List(parts)) => Ok(parts),
                Ok(other) => return Err(wrong_type(&other, "list")),
                Err(fault) => Err(fault),
            },
        });
    }
    let most = split
        .iter()
        .map(|parts| parts.as_ref().map_or(1, |own| own.len()))
        .max()
        .unwrap_or(1);
    let numbered = |count: usize| {
        (1..=count)
            .map(|at| Arc::from(format!("{name}.{at}")))
            .collect::<Vec<Arc<str>>>()
    };
    let (new, kinds) = match a.at(3) {
        Value::Null => (numbered(most.max(1)), None),
        Value::Number(count) => (numbered(count.clamp(1.0, 1024.0) as usize), None),
        kind @ Value::Type(_) => {
            let (names, kinds) = schema(kind, 0)?;
            (names.list().to_vec(), Some(kinds))
        }
        other => (names_of(other)?, None),
    };
    eval.spend(table.rows.len() * (table.width() + new.len()))?;
    let mut names = table.names.list().to_vec();
    names.splice(at..=at, new.iter().cloned());
    let mut all_kinds = table.kinds.to_vec();
    let own = kinds.map_or_else(|| vec![Kind::ANY; new.len()], |own| own.to_vec());
    all_kinds.splice(at..=at, own);
    let rows = table
        .rows
        .iter()
        .zip(split)
        .map(|(row, parts)| {
            let inner = (0..new.len()).map(|index| match &parts {
                Ok(parts) => parts
                    .get(index)
                    .cloned()
                    .unwrap_or_else(|| Ok(fill.clone())),
                Err(fault) => Err(fault.clone()),
            });
            row[..at]
                .iter()
                .cloned()
                .chain(inner)
                .chain(row[at + 1..].iter().cloned())
                .collect()
        })
        .collect();
    table_value(Table::typed(Names::new(names)?, all_kinds.into(), rows))
}

fn transform_columns(eval: &mut Eval<'_>, a: &[Value]) -> Cell {
    let table = a.table(0)?;
    let mut rules: Vec<Option<(Value, Kind)>> = (0..table.width())
        .map(|_| match a.at(2) {
            rule @ Value::Function(_) => Some((rule.clone(), Kind::ANY)),
            _ => None,
        })
        .collect();
    let mode = missing(a, 3)?;
    let is_empty = matches!(a.at(1), Value::List(items) if items.is_empty());
    let mut fills: Vec<Arc<str>> = Vec::new();
    for rule in if is_empty {
        Vec::new()
    } else {
        pairs_of(a.at(1))?
    } {
        let name = rule.text(0)?;
        let kind = if rule.has(2) {
            rule.kind(2)?.clone()
        } else {
            Kind::ANY
        };
        match table.names.position(name) {
            Some(at) => rules[at] = Some((rule.function(1)?.clone(), kind)),
            None if mode == Missing::Ignore => {}
            None if mode == Missing::UseNull => fills.push(name.clone()),
            None => {
                table.names.require(name)?;
            }
        }
    }
    eval.spend(table.rows.len() * table.width())?;
    let mut rows = Vec::with_capacity(table.rows.len());
    for row in table.rows.iter() {
        let mut cells = Vec::with_capacity(row.len());
        for (cell, rule) in row.iter().zip(&rules) {
            cells.push(match (cell, rule) {
                (Ok(value), Some((function, _))) => {
                    contained(eval.call(function, std::slice::from_ref(value)))?
                }
                _ => cell.clone(),
            });
        }
        rows.push(cells.into());
    }
    let kinds = rules
        .into_iter()
        .zip(table.kinds.iter())
        .map(|(rule, old)| rule.map_or_else(|| old.clone(), |(_, kind)| kind))
        .collect();
    let mut output = Table::typed(table.names.clone(), kinds, rows);
    for name in fills {
        let cells = vec![Ok(Value::Null); output.rows.len()];
        output = appended(&output, &name, Kind::ANY, cells)?;
    }
    table_value(output)
}
