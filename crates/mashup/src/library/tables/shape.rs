//! Создание таблиц и перестройка формы: сведение, транспонирование, профиль.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use super::{appended, places, row_key, rows, schema, table_value};
use crate::eval::{Eval, contained};
use crate::fault::Fault;
use crate::kind::{Base, Kind};
use crate::library::{
    Arguments, Missing, Row, lists, missing, names_of, pairs_of, types, values_of, wrong_type,
};
use crate::table::{Names, Row as Line, Table};
use crate::value::{Cell, Record, Value};

pub(in crate::library) const TABLE: &[Row] = &[
    ("#table", 2, 2, |_, a| from_rows(a.at(1), a.at(0))),
    ("Table.AddKey", 3, 3, |_, a| change_keys(a, types::add_key)),
    ("Table.FromColumns", 1, 2, |_, a| {
        let mut columns = Vec::new();
        for column in values_of(a.list(0)?)? {
            match column {
                Value::List(items) => columns.push(items),
                other => return Err(wrong_type(&other, "list")),
            }
        }
        let (names, kinds) = schema(a.at(1), columns.len())?;
        check_width(columns.len(), names.len())?;
        let length = columns.iter().map(|own| own.len()).max().unwrap_or(0);
        let rows = (0..length)
            .map(|at| {
                columns
                    .iter()
                    .map(|own| own.get(at).cloned().unwrap_or(Ok(Value::Null)))
                    .collect()
            })
            .collect();
        table_value(Table::typed(names, kinds, rows).with_schema(a.at(1)))
    }),
    ("Table.FromList", 1, 5, from_list),
    ("Table.FromPartitions", 2, 3, |e, a| {
        let name = a.text(0)?;
        let kind = if a.has(2) {
            a.kind(2)?.clone()
        } else {
            Kind::ANY
        };
        let mut tables = Vec::new();
        let mut nested = Vec::new();
        for pair in pairs_of(a.at(1))? {
            let table = pair.table(1)?;
            let inner = table
                .detail
                .as_ref()
                .and_then(|own| own.partition.as_deref())
                .unwrap_or_default();
            if tables.is_empty() {
                nested.extend_from_slice(inner);
            } else if nested != inner {
                nested.clear();
            }
            e.spend(table.rows.len().saturating_mul(table.width() + 1))?;
            let cells = vec![Ok(pair.at(0).clone()); table.rows.len()];
            tables.push(appended(table, name, kind.clone(), cells)?);
        }
        let mut output = if tables.is_empty() {
            Table::typed(
                Names::new(vec![name.clone()])?,
                vec![kind].into(),
                Vec::new(),
            )
        } else {
            crate::eval::appended_tables(&tables, e)?
        };
        nested.push(name.clone());
        output.detail = Some(Arc::new(crate::kind::Detail {
            partition: Some(nested),
            ..Default::default()
        }));
        table_value(output)
    }),
    ("Table.FromRecords", 1, 3, |_, a| {
        let fills = missing(a, 2)? != Missing::Error;
        table_value(rows::from_records(a.list(0)?, a.at(1), fills)?)
    }),
    ("Table.FromRows", 1, 2, |_, a| from_rows(a.at(0), a.at(1))),
    ("Table.FromValue", 1, 2, |_, a| {
        table_value(a.at(0).clone().into_table())
    }),
    ("Table.Keys", 1, 1, |_, a| {
        Ok(types::keys(a.table(0)?.detail.as_deref()))
    }),
    ("Table.Partition", 4, 4, |e, a| {
        let table = a.table(0)?;
        let at = table.names.require(a.text(1)?)?;
        let count = a.count(2)?.clamp(1, 10_000);
        let mut parts: Vec<Vec<Line>> = vec![Vec::new(); count];
        for row in table.rows.iter() {
            let Value::Number(hash) = e.call(a.at(3), &[row[at].clone()?])? else {
                return Err(Fault::expression(
                    "функция разбиения должна вернуть число",
                    "the partition function must return a number",
                ));
            };
            parts[hash.rem_euclid(count as f64) as usize].push(row.clone());
        }
        Ok(Value::list(
            parts
                .into_iter()
                .map(|rows| Value::Table(table.with_rows(rows))),
        ))
    }),
    ("Table.PartitionKey", 1, 1, |_, a| {
        Ok(types::partition(a.table(0)?.detail.as_deref()))
    }),
    ("Table.PartitionValues", 1, 1, |e, a| {
        partition_values(e, a.table(0)?)
    }),
    ("Table.Pivot", 4, 5, pivot),
    ("Table.Profile", 1, 2, profile),
    ("Table.ReplaceKeys", 2, 2, |_, a| {
        change_keys(a, types::replace_keys)
    }),
    ("Table.ReplacePartitionKey", 2, 2, |_, a| {
        change_keys(a, types::replace_partition)
    }),
    ("Table.ToColumns", 1, 1, |_, a| {
        let table = a.table(0)?;
        Ok(Value::list((0..table.width()).map(|at| {
            Value::List(table.column(at).cloned().collect())
        })))
    }),
    ("Table.ToList", 1, 2, |e, a| {
        let table = a.table(0)?;
        let mut output = Vec::with_capacity(table.rows.len());
        for row in table.rows.iter() {
            let cells = Value::List(row.iter().cloned().collect());
            output.push(if a.has(1) {
                contained(e.call(a.at(1), &[cells]))?
            } else {
                let mut parts = Vec::with_capacity(row.len());
                for cell in row.iter() {
                    parts.push(match cell.clone()? {
                        Value::Null => String::new(),
                        value => crate::library::convert::to_text(&value, e.culture)?,
                    });
                }
                Ok(Value::text(parts.join(",")))
            });
        }
        Ok(Value::List(output.into()))
    }),
    ("Table.ToRecords", 1, 1, |_, a| {
        let table = a.table(0)?;
        Ok(Value::list(table.rows.iter().map(|row| table.record(row))))
    }),
    ("Table.ToRows", 1, 1, |_, a| {
        Ok(Value::list(
            a.table(0)?
                .rows
                .iter()
                .map(|row| Value::List(row.iter().cloned().collect())),
        ))
    }),
    ("Table.Transpose", 1, 2, |e, a| {
        let table = a.table(0)?;
        e.spend(table.rows.len() * table.width())?;
        let (names, kinds) = schema(a.at(1), table.rows.len())?;
        check_width(table.rows.len(), names.len())?;
        let rows = (0..table.width())
            .map(|at| table.column(at).cloned().collect())
            .collect();
        table_value(Table::typed(names, kinds, rows).with_schema(a.at(1)))
    }),
    ("Table.Unpivot", 4, 4, |e, a| {
        let chosen = a.names(1)?;
        unpivot(e, a.table(0)?, &chosen, a.text(2)?, a.text(3)?)
    }),
    ("Table.UnpivotOtherColumns", 4, 4, |e, a| {
        let table = a.table(0)?;
        let kept = a.names(1)?;
        places(table, &kept)?;
        let chosen: Vec<_> = table
            .names
            .list()
            .iter()
            .filter(|name| !kept.contains(name))
            .cloned()
            .collect();
        unpivot(e, table, &chosen, a.text(2)?, a.text(3)?)
    }),
    ("Tables.GetRelationships", 1, 2, |_, _| {
        table_value(Table::new(Names::numbered(0), Vec::new()))
    }),
];

fn change_keys(a: &[Value], change: fn(Kind, &[Value]) -> Result<Kind, Fault>) -> Cell {
    let mut table = a.table(0)?.clone();
    table.detail = change(table.kind(), a)?.detail;
    table_value(table)
}

/// По одной строке на сочетание значений ключа, в порядке первого появления.
fn partition_values(eval: &mut Eval<'_>, table: &Table) -> Cell {
    let Some(names) = table
        .detail
        .as_ref()
        .and_then(|own| own.partition.as_deref())
    else {
        return table_value(Table::new(Names::numbered(0), Vec::new()));
    };
    let columns = places(table, names)?;
    let kinds = columns.iter().map(|at| table.kinds[*at].clone()).collect();
    let mut seen = HashSet::new();
    let mut rows = Vec::new();
    for row in table.rows.iter() {
        eval.tick()?;
        if seen.insert(row_key(row, &columns)?) {
            eval.spend(columns.len())?;
            rows.push(columns.iter().map(|at| row[*at].clone()).collect());
        }
    }
    table_value(Table::typed(Names::new(names.to_vec())?, kinds, rows))
}

fn check_width(given: usize, expected: usize) -> Result<(), Fault> {
    if given == expected {
        return Ok(());
    }
    Err(Fault::expression(
        format!("столбцов {given}, а имён {expected}"),
        format!("{given} columns were given, expected {expected}"),
    ))
}

fn from_rows(source: &Value, columns: &Value) -> Cell {
    let Value::List(source) = source else {
        return Err(wrong_type(source, "list"));
    };
    let mut rows: Vec<Line> = Vec::with_capacity(source.len());
    for row in source.iter() {
        match row.clone()? {
            Value::List(cells) => rows.push(cells),
            other => return Err(wrong_type(&other, "list")),
        }
    }
    let (names, kinds) = schema(columns, rows.first().map_or(0, |row| row.len()))?;
    for row in &rows {
        check_width(row.len(), names.len())?;
    }
    table_value(Table::typed(names, kinds, rows).with_schema(columns))
}

/// Лишние значения: 0 — список в последнем столбце, 1 — ошибка, 2 — отбросить.
fn from_list(eval: &mut Eval<'_>, a: &[Value]) -> Cell {
    let mut rows = Vec::new();
    for item in a.list(0)?.iter() {
        let item = item.clone()?;
        let cells = match a.at(1) {
            Value::Function(_) => match eval.call(a.at(1), &[item])? {
                Value::List(cells) => cells,
                other => return Err(wrong_type(&other, "list")),
            },
            // Без разделителя текст делится по запятым.
            _ => match item {
                Value::Text(text) => text.split(',').map(|own| Ok(Value::text(own))).collect(),
                other => return Err(wrong_type(&other, "text")),
            },
        };
        rows.push(cells);
    }
    let most = rows.iter().map(|own| own.len()).max().unwrap_or(1);
    let (names, kinds) = schema(a.at(2), most)?;
    let width = names.len();
    let extra = a.number_or(4, 1.0)? as i32;
    let rows: Result<Vec<Line>, Fault> = rows
        .into_iter()
        .map(|cells| {
            if cells.len() > width && extra == 1 {
                check_width(cells.len(), width)?;
            }
            let mut row: Vec<Cell> = cells.iter().take(width).cloned().collect();
            row.resize(width, Ok(a.at(3).clone()));
            if extra == 0 && width > 0 {
                let rest = cells.get(width - 1..).unwrap_or_default();
                row[width - 1] = Ok(Value::List(rest.into()));
            }
            Ok(row.into())
        })
        .collect();
    table_value(Table::typed(names, kinds, rows?).with_schema(a.at(2)))
}

fn pivot(eval: &mut Eval<'_>, a: &[Value]) -> Cell {
    let table = a.table(0)?;
    let columns = names_of(a.at(1))?;
    let attribute = table.names.require(a.text(2)?)?;
    let value = table.names.require(a.text(3)?)?;
    let kept: Vec<usize> = (0..table.width())
        .filter(|at| *at != attribute && *at != value)
        .collect();
    let index: HashMap<&str, usize> = columns
        .iter()
        .enumerate()
        .map(|(at, name)| (&**name, at))
        .collect();
    let mut groups: HashMap<Vec<u8>, usize> = HashMap::new();
    let mut output: Vec<(&Line, Vec<Vec<Cell>>)> = Vec::new();
    for row in table.rows.iter() {
        let key = row_key(row, &kept)?;
        let place = *groups.entry(key).or_insert_with(|| {
            output.push((row, vec![Vec::new(); columns.len()]));
            output.len() - 1
        });
        let name = match row[attribute].clone()? {
            Value::Text(name) => name,
            Value::Null => continue,
            other => return Err(wrong_type(&other, "text")),
        };
        if let Some(at) = index.get(&*name) {
            output[place].1[*at].push(row[value].clone());
        }
    }
    eval.spend(output.len() * (kept.len() + columns.len()))?;
    let mut rows = Vec::with_capacity(output.len());
    for (row, parts) in output {
        let mut cells: Vec<Cell> = kept.iter().map(|at| row[*at].clone()).collect();
        for part in parts {
            cells.push(if a.has(4) {
                contained(eval.call(a.at(4), &[Value::List(part.into())]))?
            } else {
                match &part[..] {
                    [] => Ok(Value::Null),
                    [one] => one.clone(),
                    _ => Err(Fault::expression(
                        "для одной ячейки несколько значений, задайте функцию сведения",
                        "there were too many elements in the enumeration to complete the operation",
                    )),
                }
            });
        }
        rows.push(cells.into());
    }
    let mut names: Vec<Arc<str>> = kept
        .iter()
        .map(|at| table.names.list()[*at].clone())
        .collect();
    let mut kinds: Vec<Kind> = kept.iter().map(|at| table.kinds[*at].clone()).collect();
    kinds.extend(vec![table.kinds[value].clone(); columns.len()]);
    names.extend(columns);
    table_value(Table::typed(Names::new(names)?, kinds.into(), rows))
}

/// Столбцы превращаются в пары «имя — значение». Пустые значения пропускаются.
fn unpivot(
    eval: &mut Eval<'_>,
    table: &Table,
    chosen: &[Arc<str>],
    attribute: &Arc<str>,
    value: &Arc<str>,
) -> Cell {
    let places = places(table, chosen)?;
    let kept: Vec<usize> = (0..table.width())
        .filter(|at| !places.contains(at))
        .collect();
    let mut names: Vec<Arc<str>> = kept
        .iter()
        .map(|at| table.names.list()[*at].clone())
        .collect();
    names.extend([attribute.clone(), value.clone()]);
    let mut kinds: Vec<Kind> = kept.iter().map(|at| table.kinds[*at].clone()).collect();
    kinds.extend([Kind::new(Base::Text), Kind::ANY]);
    eval.spend(table.rows.len() * places.len() * names.len())?;
    let mut rows = Vec::new();
    for row in table.rows.iter() {
        for (at, name) in places.iter().zip(chosen) {
            if matches!(row[*at], Ok(Value::Null)) {
                continue;
            }
            rows.push(
                kept.iter()
                    .map(|own| row[*own].clone())
                    .chain([Ok(Value::Text(name.clone())), row[*at].clone()])
                    .collect(),
            );
        }
    }
    table_value(Table::typed(Names::new(names)?, kinds.into(), rows))
}

/// Сводка по столбцам: границы, среднее, пустые и различные значения.
fn profile(_: &mut Eval<'_>, a: &[Value]) -> Cell {
    let table = a.table(0)?;
    let mut records = Vec::with_capacity(table.width());
    for (at, name) in table.names.list().iter().enumerate() {
        let cells: Vec<Cell> = table.column(at).cloned().collect();
        let present = lists::present(&cells)?;
        let mut least: Option<&Value> = None;
        let mut most: Option<&Value> = None;
        let mut is_ordered = true;
        for value in &present {
            for (slot, wanted) in [(&mut least, false), (&mut most, true)] {
                let wins = match slot {
                    None => true,
                    Some(own) => match value.compare(own) {
                        Ok(order) => order.is_gt() == wanted && !order.is_eq(),
                        Err(_) => {
                            is_ordered = false;
                            false
                        }
                    },
                };
                if wins {
                    *slot = Some(value);
                }
            }
        }
        let bound =
            |value: Option<&Value>| Ok(value.filter(|_| is_ordered).cloned().unwrap_or_default());
        let distinct: std::collections::HashSet<Vec<u8>> = cells
            .iter()
            .map(|cell| crate::value::key_of([cell]))
            .collect::<Result<_, _>>()?;
        records.push(Ok(Value::Record(Record::new(vec![
            ("Column".into(), Ok(Value::Text(name.clone()))),
            ("Min".into(), bound(least)),
            ("Max".into(), bound(most)),
            (
                "Average".into(),
                Ok(lists::average(&cells).unwrap_or_default()),
            ),
            (
                "StandardDeviation".into(),
                Ok(lists::deviation(&cells).unwrap_or_default()),
            ),
            ("Count".into(), Ok(Value::Number(cells.len() as f64))),
            (
                "NullCount".into(),
                Ok(Value::Number((cells.len() - present.len()) as f64)),
            ),
            (
                "DistinctCount".into(),
                Ok(Value::Number(distinct.len() as f64)),
            ),
        ])?)));
    }
    table_value(rows::from_records(&records, &Value::Null, false)?)
}
