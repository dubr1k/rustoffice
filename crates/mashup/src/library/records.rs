use std::sync::Arc;

use super::{Arguments, Missing, Row, missing, names_of, pairs_of, values_of, wrong_type};
use crate::eval::{Eval, contained};
use crate::fault::Fault;
use crate::table::{Names, Table};
use crate::value::{Cell, Record, Value};

pub(super) const TABLE: &[Row] = &[
    ("Record.AddField", 3, 4, |_, a| {
        let mut fields = fields(a.record(0)?);
        fields.push((a.text(1)?.clone(), Ok(a.at(2).clone())));
        built(fields)
    }),
    ("Record.Combine", 1, 1, |_, a| {
        let mut output = Record::new(Vec::new())?;
        for value in values_of(a.list(0)?)? {
            match value {
                Value::Record(record) => output = crate::eval::merged(&output, &record)?,
                other => return Err(wrong_type(&other, "record")),
            }
        }
        Ok(Value::Record(output))
    }),
    ("Record.Field", 2, 2, |e, a| {
        a.record(0)?;
        let cell = crate::eval::field(a.at(0), a.text(1)?, false);
        e.ready(cell)
    }),
    ("Record.FieldCount", 1, 1, |_, a| {
        Ok(Value::Number(a.record(0)?.names.len() as f64))
    }),
    ("Record.FieldNames", 1, 1, |_, a| {
        Ok(Value::list(
            a.record(0)?.names.list().iter().cloned().map(Value::Text),
        ))
    }),
    ("Record.FieldOrDefault", 2, 3, |_, a| {
        if !a.has(0) {
            return Ok(a.at(2).clone());
        }
        match a.record(0)?.get(a.text(1)?) {
            Some(cell) => cell.clone(),
            None => Ok(a.at(2).clone()),
        }
    }),
    ("Record.FieldValues", 1, 1, |_, a| {
        Ok(Value::List(a.record(0)?.cells.iter().cloned().collect()))
    }),
    ("Record.FromList", 2, 2, |_, a| {
        let items = a.list(0)?;
        let names = match a.at(1) {
            Value::Type(kind) => kind
                .parts
                .iter()
                .flat_map(|parts| parts.iter().map(|(name, _)| name.clone()))
                .collect(),
            other => names_of(other)?,
        };
        if names.len() != items.len() {
            return Err(Fault::expression(
                format!("значений {}, а полей {}", items.len(), names.len()),
                format!("{} values for {} fields", items.len(), names.len()),
            ));
        }
        built(names.into_iter().zip(items.iter().cloned()).collect())
    }),
    ("Record.FromTable", 1, 1, |_, a| {
        let table = a.table(0)?;
        let (name, value) = (table.names.require("Name")?, table.names.require("Value")?);
        let mut fields = Vec::with_capacity(table.rows.len());
        for row in table.rows.iter() {
            match row[name].clone()? {
                Value::Text(name) => fields.push((name, row[value].clone())),
                other => return Err(wrong_type(&other, "text")),
            }
        }
        built(fields)
    }),
    ("Record.HasFields", 2, 2, |_, a| {
        let record = a.record(0)?;
        Ok(Value::Logical(
            a.names(1)?.iter().all(|name| record.get(name).is_some()),
        ))
    }),
    ("Record.RemoveFields", 2, 3, |_, a| {
        let record = a.record(0)?;
        let names = a.names(1)?;
        check(record, &names, missing(a, 2)?)?;
        let mut fields = fields(record);
        fields.retain(|(name, _)| !names.contains(name));
        built(fields)
    }),
    ("Record.RenameFields", 2, 3, |_, a| {
        let record = a.record(0)?;
        let mode = missing(a, 2)?;
        let mut fields = fields(record);
        for pair in pairs_of(a.at(1))? {
            let (old, new) = (pair.text(0)?, pair.text(1)?);
            check(record, std::slice::from_ref(old), mode)?;
            if let Some(at) = record.names.position(old) {
                fields[at].0 = new.clone();
            }
        }
        built(fields)
    }),
    ("Record.ReorderFields", 2, 3, |_, a| {
        let record = a.record(0)?;
        let mut order = a.names(1)?;
        check(record, &order, missing(a, 2)?)?;
        order.retain(|name| record.get(name).is_some());
        let mut next = order.iter();
        let fields = record
            .fields()
            .map(|(name, cell)| {
                if !order.contains(name) {
                    return (name.clone(), cell.clone());
                }
                let name = next.next().unwrap_or(name);
                let cell = record.get(name).cloned();
                (name.clone(), cell.unwrap_or(Ok(Value::Null)))
            })
            .collect();
        built(fields)
    }),
    ("Record.SelectFields", 2, 3, |_, a| {
        let record = a.record(0)?;
        let names = a.names(1)?;
        let mode = missing(a, 2)?;
        check(record, &names, mode)?;
        let mut fields = Vec::with_capacity(names.len());
        for name in names {
            match record.get(&name) {
                Some(cell) => fields.push((name, cell.clone())),
                None if mode == Missing::UseNull => fields.push((name, Ok(Value::Null))),
                None => {}
            }
        }
        built(fields)
    }),
    ("Record.ToList", 1, 1, |_, a| {
        Ok(Value::List(a.record(0)?.cells.iter().cloned().collect()))
    }),
    ("Record.ToTable", 1, 1, |_, a| {
        let rows = a
            .record(0)?
            .fields()
            .map(|(name, cell)| Arc::from([Ok(Value::Text(name.clone())), cell.clone()]))
            .collect();
        let names = Names::new(vec!["Name".into(), "Value".into()])?;
        Ok(Value::Table(Table::new(names, rows)))
    }),
    ("Record.TransformFields", 2, 3, |e, a| {
        let record = a.record(0)?;
        let mode = missing(a, 2)?;
        let mut fields = fields(record);
        for rule in pairs_of(a.at(1))? {
            let name = rule.text(0)?;
            check(record, std::slice::from_ref(name), mode)?;
            match record.names.position(name) {
                Some(at) => fields[at].1 = transformed(e, &rule, &fields[at].1)?,
                None if mode == Missing::UseNull => {
                    let cell = transformed(e, &rule, &Ok(Value::Null))?;
                    fields.push((name.clone(), cell));
                }
                None => {}
            }
        }
        built(fields)
    }),
];

fn transformed(eval: &mut Eval<'_>, rule: &[Value], cell: &Cell) -> Result<Cell, Fault> {
    match cell {
        Ok(value) => contained(eval.call(rule.function(1)?, std::slice::from_ref(value))),
        Err(fault) => Ok(Err(fault.clone())),
    }
}

fn fields(record: &Record) -> Vec<(Arc<str>, Cell)> {
    record
        .fields()
        .map(|(name, cell)| (name.clone(), cell.clone()))
        .collect()
}

fn built(fields: Vec<(Arc<str>, Cell)>) -> Cell {
    Ok(Value::Record(Record::new(fields)?))
}

fn check(record: &Record, names: &[Arc<str>], mode: Missing) -> Result<(), Fault> {
    if mode != Missing::Error {
        return Ok(());
    }
    for name in names {
        if record.get(name).is_none() {
            return Err(Fault::expression(
                format!("поле {name} не найдено в записи"),
                format!("the field '{name}' of the record wasn't found"),
            ));
        }
    }
    Ok(())
}
