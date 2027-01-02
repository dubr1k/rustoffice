//! Соединения, группировка и раскрытие вложенных таблиц.

use std::collections::HashMap;
use std::sync::Arc;

use super::{appended, as_table, places, row_key, table_value};
use crate::eval::{Eval, contained};
use crate::fault::Fault;
use crate::kind::{Base, Kind};
use crate::library::{Arguments, Row, arity, names_of, pairs_of, values_of, wrong_type};
use crate::table::{Names, Row as Line, Table};
use crate::value::{Cell, Value};

pub(in crate::library) const TABLE: &[Row] = &[
    ("Table.AddJoinColumn", 5, 5, |e, a| {
        nested(e, a.table(0)?, a.at(1), a.table(2)?, a.at(3), a.text(4)?, 1)
    }),
    ("Table.AggregateTableColumn", 3, 3, |e, a| {
        let table = a.table(0)?;
        let at = table.names.require(a.text(1)?)?;
        let rules = pairs_of(a.at(2))?;
        let mut new = Vec::with_capacity(rules.len());
        for rule in &rules {
            new.push(rule.text(2)?.clone());
        }
        let mut rows = Vec::with_capacity(table.rows.len());
        for row in table.rows.iter() {
            let mut cells = Vec::with_capacity(rules.len());
            for rule in &rules {
                cells.push(match row[at].clone()? {
                    Value::Null => Ok(Value::Null),
                    inner => {
                        let column = crate::eval::field(&inner, rule.text(0)?, false)?;
                        contained(e.call(rule.function(1)?, &[column]))?
                    }
                });
            }
            rows.push(vec![(row, cells)]);
        }
        replaced(table, at, &new, rows)
    }),
    ("Table.Combine", 1, 2, |e, a| {
        let tables: Result<Vec<_>, _> = values_of(a.list(0)?)?.iter().map(as_table).collect();
        let output = crate::eval::appended_tables(&tables?, e)?;
        if a.has(1) {
            let (names, _) = super::schema(a.at(1), 0)?;
            return table_value(crate::eval::select_columns(&output, names.list(), true)?);
        }
        table_value(output)
    }),
    ("Table.ExpandListColumn", 2, 2, |e, a| {
        let table = a.table(0)?;
        let name = a.text(1)?;
        let at = table.names.require(name)?;
        let mut rows = Vec::with_capacity(table.rows.len());
        for row in table.rows.iter() {
            let items = match &row[at] {
                Ok(Value::List(items)) if !items.is_empty() => {
                    items.iter().map(|item| vec![item.clone()]).collect()
                }
                Ok(Value::List(_) | Value::Null) => vec![vec![Ok(Value::Null)]],
                Ok(other) => return Err(wrong_type(other, "list")),
                Err(fault) => vec![vec![Err(fault.clone())]],
            };
            e.spend(items.len() * table.width())?;
            rows.push(items.into_iter().map(|cells| (row, cells)).collect());
        }
        replaced(table, at, std::slice::from_ref(name), rows)
    }),
    ("Table.ExpandRecordColumn", 3, 4, |_, a| {
        let table = a.table(0)?;
        let at = table.names.require(a.text(1)?)?;
        let names = a.names(2)?;
        let new = if a.has(3) { a.names(3)? } else { names.clone() };
        let mut rows = Vec::with_capacity(table.rows.len());
        for row in table.rows.iter() {
            let cells = names
                .iter()
                .map(|name| match &row[at] {
                    Ok(Value::Record(record)) => {
                        record.get(name).cloned().unwrap_or(Ok(Value::Null))
                    }
                    Ok(Value::Null) => Ok(Value::Null),
                    Ok(other) => Err(wrong_type(other, "record")),
                    Err(fault) => Err(fault.clone()),
                })
                .collect();
            rows.push(vec![(row, cells)]);
        }
        replaced(table, at, &new, rows)
    }),
    ("Table.ExpandTableColumn", 3, 4, |e, a| {
        let table = a.table(0)?;
        let at = table.names.require(a.text(1)?)?;
        let names = a.names(2)?;
        let new = if a.has(3) { a.names(3)? } else { names.clone() };
        let mut rows = Vec::with_capacity(table.rows.len());
        for row in table.rows.iter() {
            let blank = || vec![(row, vec![Ok(Value::Null); names.len()])];
            rows.push(match &row[at] {
                Ok(Value::Table(inner)) if !inner.rows.is_empty() => {
                    let places: Vec<_> = names
                        .iter()
                        .map(|name| inner.names.position(name))
                        .collect();
                    e.spend(inner.rows.len() * (table.width() + names.len()))?;
                    inner
                        .rows
                        .iter()
                        .map(|own| {
                            let cells = places
                                .iter()
                                .map(|at| at.map_or(Ok(Value::Null), |at| own[at].clone()))
                                .collect();
                            (row, cells)
                        })
                        .collect()
                }
                Ok(Value::Table(_) | Value::Null) => blank(),
                Ok(other) => return Err(wrong_type(other, "table")),
                Err(fault) => vec![(row, vec![Err(fault.clone()); names.len()])],
            });
        }
        replaced(table, at, &new, rows)
    }),
    ("Table.Group", 3, 5, group),
    ("Table.Join", 4, 7, join),
    ("Table.NestedJoin", 5, 7, |e, a| {
        let kind = join_kind(a.number_or(5, 1.0)?)?;
        let other = right(e, a.at(2))?;
        nested(e, a.table(0)?, a.at(1), &other, a.at(3), a.text(4)?, kind)
    }),
];

/// Правая таблица может быть функцией без аргументов.
pub(super) fn right(eval: &mut Eval<'_>, value: &Value) -> Result<Table, Fault> {
    match value {
        Value::Function(_) => as_table(&eval.call(value, &[])?),
        other => as_table(other),
    }
}

/// Строка источника и новые ячейки вместо раскрываемой.
type Expanded<'t> = Vec<(&'t Line, Vec<Cell>)>;

/// Ставит новые столбцы вместо одного. На строку источника приходится
/// несколько строк ответа.
fn replaced(table: &Table, at: usize, new: &[Arc<str>], rows: Vec<Expanded<'_>>) -> Cell {
    let mut names = table.names.list().to_vec();
    names.splice(at..=at, new.iter().cloned());
    let mut kinds = table.kinds.to_vec();
    kinds.splice(at..=at, vec![Kind::ANY; new.len()]);
    let rows = rows
        .into_iter()
        .flatten()
        .map(|(row, cells)| {
            row[..at]
                .iter()
                .cloned()
                .chain(cells)
                .chain(row[at + 1..].iter().cloned())
                .collect()
        })
        .collect();
    table_value(Table::typed(Names::new(names)?, kinds.into(), rows))
}

type Matches = HashMap<Vec<u8>, Vec<usize>>;

/// Номера строк по ключу. Ключ с `null` соединяется с `null`, как в M.
fn indexed(table: &Table, places: &[usize]) -> Result<Matches, Fault> {
    let mut output = Matches::with_capacity(table.rows.len());
    for (at, row) in table.rows.iter().enumerate() {
        output.entry(row_key(row, places)?).or_default().push(at);
    }
    Ok(output)
}

pub(super) fn key_places(
    left: &Table,
    left_key: &Value,
    right: &Table,
    right_key: &Value,
) -> Result<(Vec<usize>, Vec<usize>), Fault> {
    let left = places(left, &names_of(left_key)?)?;
    let right = places(right, &names_of(right_key)?)?;
    if left.len() != right.len() {
        return Err(Fault::expression(
            "в ключах соединения разное число столбцов",
            "the join keys have different numbers of columns",
        ));
    }
    Ok((left, right))
}

/// Вид соединения: 0 внутреннее, 1 левое, 2 правое, 3 полное, 4 левое анти, 5
/// правое анти, 6 левое полу, 7 правое полу.
pub(super) fn join_kind(number: f64) -> Result<i32, Fault> {
    if (0.0..=7.0).contains(&number) {
        return Ok(number as i32);
    }
    Err(Fault::expression(
        "неизвестный вид соединения",
        "unknown join kind",
    ))
}

/// Соединение, которое кладёт найденные строки вложенной таблицей.
pub(super) struct Nested<'t> {
    left: &'t Table,
    right: &'t Table,
    kind: i32,
    used: Vec<bool>,
    rows: Vec<Line>,
    cells: Vec<Cell>,
}

impl<'t> Nested<'t> {
    pub fn new(left: &'t Table, right: &'t Table, kind: i32) -> Self {
        Self {
            left,
            right,
            kind,
            used: vec![false; right.rows.len()],
            rows: Vec::new(),
            cells: Vec::new(),
        }
    }

    /// Строка левой таблицы, номера найденных строк правой и сами строки.
    pub fn add(&mut self, row: usize, found: &[usize], inner: Vec<Line>) {
        for at in found {
            self.used[*at] = true;
        }
        let keeps = match self.kind {
            1 | 3 => true,
            4 => found.is_empty(),
            5 | 7 => false,
            _ => !found.is_empty(),
        };
        if keeps {
            self.rows.push(self.left.rows[row].clone());
            let inner = self.right.with_rows(inner);
            self.cells.push(Ok(Value::Table(inner)));
        }
    }

    pub fn finish(mut self, name: &str) -> Cell {
        let wanted = match self.kind {
            7 => Some(true),
            2 | 3 | 5 => Some(false),
            _ => None,
        };
        if let Some(wanted) = wanted {
            let rows = self.right.rows.iter().zip(&self.used);
            let rows: Vec<Line> = rows
                .filter(|(_, used)| **used == wanted)
                .map(|(row, _)| row.clone())
                .collect();
            if wanted || !rows.is_empty() {
                let blank = vec![Ok(Value::Null); self.left.width()];
                self.rows.push(blank.into());
                let inner = self.right.with_rows(rows);
                self.cells.push(Ok(Value::Table(inner)));
            }
        }
        let names = self.right.names.list().iter().cloned();
        let inner = Kind {
            parts: Some(names.zip(self.right.kinds.iter().cloned()).collect()),
            ..Kind::new(Base::Table)
        };
        let left = self.left.with_rows(self.rows);
        table_value(appended(&left, name, inner, self.cells)?)
    }
}

fn nested(
    eval: &mut Eval<'_>,
    left: &Table,
    left_key: &Value,
    right: &Table,
    right_key: &Value,
    name: &str,
    kind: i32,
) -> Cell {
    let (left_places, right_places) = key_places(left, left_key, right, right_key)?;
    let index = indexed(right, &right_places)?;
    eval.spend(left.rows.len() * (left.width() + 1))?;
    let mut output = Nested::new(left, right, kind);
    for (number, row) in left.rows.iter().enumerate() {
        let found = index.get(&row_key(row, &left_places)?);
        let found = found.map_or(&[][..], Vec::as_slice);
        let inner = found.iter().map(|at| right.rows[*at].clone()).collect();
        output.add(number, found, inner);
    }
    output.finish(name)
}

fn join(eval: &mut Eval<'_>, a: &[Value]) -> Cell {
    let (left, right) = (a.table(0)?, right(eval, a.at(2))?);
    let kind = a.number_or(4, 0.0)? as i32;
    let (left_places, right_places) = key_places(left, a.at(1), &right, a.at(3))?;
    // Одинаковые имена допустимы только у столбцов ключа.
    let mut extra = Vec::new();
    for (at, name) in right.names.list().iter().enumerate() {
        match left.names.position(name) {
            None => extra.push(at),
            Some(own) => {
                let is_key = left_places
                    .iter()
                    .zip(&right_places)
                    .any(|(a, b)| *a == own && *b == at);
                if !is_key {
                    return Err(Fault::expression(
                        format!("столбец {name} есть в обеих таблицах"),
                        format!("the column {name} exists in both tables"),
                    ));
                }
            }
        }
    }
    let index = indexed(&right, &right_places)?;
    let mut used = vec![false; right.rows.len()];
    let names = left.names.list().iter().cloned();
    let names = names.chain(extra.iter().map(|at| right.names.list()[*at].clone()));
    let names = Names::new(names.collect())?;
    let kinds = left.kinds.iter().cloned();
    let kinds: Arc<[Kind]> = kinds
        .chain(extra.iter().map(|at| right.kinds[*at].clone()))
        .collect();
    let mut rows: Vec<Line> = Vec::new();
    let width = names.len();
    for row in left.rows.iter() {
        let found = index.get(&row_key(row, &left_places)?);
        for at in found.into_iter().flatten() {
            used[*at] = true;
        }
        let blank = || {
            row.iter()
                .cloned()
                .chain(extra.iter().map(|_| Ok(Value::Null)))
                .collect()
        };
        match (kind, found) {
            (0..=3, Some(found)) => {
                eval.spend(found.len() * width)?;
                for at in found {
                    let other = &right.rows[*at];
                    rows.push(
                        row.iter()
                            .cloned()
                            .chain(extra.iter().map(|at| other[*at].clone()))
                            .collect(),
                    );
                }
            }
            (1 | 3 | 4, None) | (6, Some(_)) => rows.push(blank()),
            _ => {}
        }
    }
    let wants = match kind {
        2 | 3 | 5 => Some(false),
        7 => Some(true),
        _ => None,
    };
    if let Some(wants) = wants {
        for (at, row) in right.rows.iter().enumerate() {
            if used[at] != wants {
                continue;
            }
            let mut cells = vec![Ok(Value::Null); left.width()];
            for (own, other) in left_places.iter().zip(&right_places) {
                if left.names.list()[*own] == right.names.list()[*other] {
                    cells[*own] = row[*other].clone();
                }
            }
            cells.extend(extra.iter().map(|at| row[*at].clone()));
            rows.push(cells.into());
        }
    }
    table_value(Table::typed(names, kinds, rows))
}

fn group(eval: &mut Eval<'_>, a: &[Value]) -> Cell {
    let table = a.table(0)?;
    let names = a.names(1)?;
    let places = places(table, &names)?;
    let is_local = a.has(3) && a.number(3)? == 0.0;
    let comparer = a.at(4);
    let mut groups: Vec<Vec<usize>> = Vec::new();
    if comparer.is_null() {
        let mut index: HashMap<Vec<u8>, usize> = HashMap::new();
        let mut last: Option<Vec<u8>> = None;
        for (at, row) in table.rows.iter().enumerate() {
            let key = row_key(row, &places)?;
            if is_local {
                if last.as_ref() != Some(&key) {
                    groups.push(Vec::new());
                    last = Some(key);
                }
                groups.last_mut().into_iter().for_each(|own| own.push(at));
            } else {
                let next = groups.len();
                let place = *index.entry(key).or_insert(next);
                if place == next {
                    groups.push(Vec::new());
                }
                groups[place].push(at);
            }
        }
    } else {
        // Своё сравнение получает записи ключей или сами значения.
        let value = |row: &Line| -> Cell {
            if arity(comparer) == 2 && places.len() == 1 && a.at(1).type_name() == "text" {
                return row[places[0]].clone();
            }
            let fields = names
                .iter()
                .zip(&places)
                .map(|(name, at)| (name.clone(), row[*at].clone()))
                .collect();
            Ok(Value::Record(crate::value::Record::new(fields)?))
        };
        let mut keys: Vec<Value> = Vec::new();
        for (at, row) in table.rows.iter().enumerate() {
            let own = value(row)?;
            let mut found = None;
            let start = if is_local {
                keys.len().saturating_sub(1)
            } else {
                0
            };
            for (place, key) in keys.iter().enumerate().skip(start) {
                let answer = eval.call(comparer, &[key.clone(), own.clone()])?;
                if crate::library::criteria::sign(&answer)?.is_eq() {
                    found = Some(place);
                    break;
                }
            }
            match found {
                Some(place) => groups[place].push(at),
                None => {
                    keys.push(own);
                    groups.push(vec![at]);
                }
            }
        }
    }
    let is_empty = matches!(a.at(2), Value::List(items) if items.is_empty());
    let rules = if is_empty {
        Vec::new()
    } else {
        pairs_of(a.at(2))?
    };
    eval.spend(table.rows.len() + groups.len() * (places.len() + rules.len()))?;
    let mut output_names = names.clone();
    let mut kinds: Vec<Kind> = places.iter().map(|at| table.kinds[*at].clone()).collect();
    for rule in &rules {
        output_names.push(rule.text(0)?.clone());
        kinds.push(if rule.has(2) {
            rule.kind(2)?.clone()
        } else {
            Kind::ANY
        });
    }
    let mut rows = Vec::with_capacity(groups.len());
    for members in &groups {
        let first = &table.rows[members[0]];
        let mut cells: Vec<Cell> = places.iter().map(|at| first[*at].clone()).collect();
        let part = table.with_rows(members.iter().map(|at| table.rows[*at].clone()).collect());
        let part = Value::Table(part);
        for rule in &rules {
            cells.push(contained(
                eval.call(rule.function(1)?, std::slice::from_ref(&part)),
            )?);
        }
        rows.push(cells.into());
    }
    table_value(Table::typed(Names::new(output_names)?, kinds.into(), rows))
}
