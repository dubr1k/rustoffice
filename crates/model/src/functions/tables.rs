//! Функции, которые строят таблицы.

use std::collections::HashMap;
use std::rc::Rc;

use super::{ANY, Arguments, Function, number, plain, table};
use crate::context::Context;
use crate::dataset::Place;
use crate::eval::{
    Eval, Header, Line, Node, Out, Rel, combinations_in, header, line_key, wrong_width,
};
use crate::fault::Fault;
use crate::scalar::{Key, Scalar};

pub(super) static TABLE: &[Function] = &[
    table("ADDCOLUMNS", 1, ANY, |eval, a| {
        let rel = a.table(0, eval)?;
        let added = named(eval, a, 1)?;
        let lines = extended(eval, &rel, &added)?;
        let mut columns = rel.columns.to_vec();
        columns.extend(added.iter().map(|(name, _)| header(name)));
        Ok(Rel::new(columns, lines).into())
    }),
    table("CROSSJOIN", 1, ANY, |eval, a| {
        let mut output = Rel::new(Vec::new(), vec![Rc::from([])]);
        for at in 0..a.len() {
            let next = a.table(at, eval)?;
            output = crossed(eval, &output, &next)?;
        }
        Ok(output.into())
    }),
    table("CURRENTGROUP", 0, 0, |eval, _| {
        eval.group
            .as_ref()
            .map(|own| (**own).clone().into())
            .ok_or_else(|| {
                Fault::new(
                    "CURRENTGROUP допустима только внутри GROUPBY",
                    "CURRENTGROUP can only be used inside GROUPBY",
                )
            })
    }),
    table("DATATABLE", 3, ANY, |eval, a| {
        // Пары «имя, тип» и набор строк в фигурных скобках.
        let mut columns = Vec::new();
        for at in (0..a.len() - 1).step_by(2) {
            columns.push(header(&a.name(at, eval)?));
        }
        let Some(Node::Rows(rows)) = a.node(a.len() - 1) else {
            return Err(Fault::new(
                "нужны строки в скобках",
                "rows in braces are required",
            ));
        };
        let mut lines: Vec<Line> = Vec::new();
        for row in rows {
            let (Node::Rows(cells) | Node::Tuple(cells)) = row else {
                return Err(Fault::new("строка без скобок", "a row without braces"));
            };
            if cells.len() != columns.len() {
                return Err(wrong_width(cells.len(), columns.len()));
            }
            let cells: Result<Vec<Scalar>, Fault> =
                cells.iter().map(|cell| eval.value(cell)).collect();
            lines.push(cells?.into());
        }
        Ok(Rel::new(columns, lines).into())
    }),
    table("EXCEPT", 2, 2, |eval, a| compared(eval, a, false)),
    table("GENERATE", 2, 2, |eval, a| generate(eval, a, false)),
    table("GENERATEALL", 2, 2, |eval, a| generate(eval, a, true)),
    table("GENERATESERIES", 2, 3, |eval, a| {
        let (first, last) = (a.value(0, eval)?, a.value(1, eval)?);
        let step = a.number_or(2, eval, 1.0)?;
        if step <= 0.0 {
            return Err(Fault::new(
                "шаг должен быть больше нуля",
                "the step must be positive",
            ));
        }
        let (low, high) = (first.number_or_zero()?, last.number_or_zero()?);
        let count = ((high - low) / step + 1e-9).floor();
        let is_date = matches!(first, Scalar::Date(_));
        let mut lines: Vec<Line> = Vec::new();
        if count >= 0.0 {
            eval.spend(count.min(1e15) as usize)?;
            for at in 0..=count as u64 {
                let value = low + step * at as f64;
                lines.push(Rc::from([if is_date {
                    Scalar::Date(value)
                } else {
                    Scalar::Number(value)
                }]));
            }
        }
        Ok(Rel::new(vec![header("Value")], lines).into())
    }),
    table("GROUPBY", 1, ANY, |eval, a| {
        let rel = a.table(0, eval)?;
        let split = a
            .iter()
            .skip(1)
            .position(|own| !matches!(own, Some(Node::Column { .. })))
            .map_or(a.len(), |at| at + 1);
        let keys = positions(&rel, &a[1..split])?;
        let added = named(eval, a, split)?;
        let (order, groups) = grouped(eval, &rel, &keys);
        let mut columns: Vec<Header> = keys.iter().map(|at| rel.columns[*at].clone()).collect();
        columns.extend(added.iter().map(|(name, _)| header(name)));
        let mut lines = Vec::with_capacity(order.len());
        for (line, members) in order.into_iter().zip(groups) {
            let group = Rc::new(rel.pick(&members));
            let before = eval.group.replace(group);
            let mut cells = line.to_vec();
            let mut failure = None;
            for (_, node) in &added {
                match eval.value(node) {
                    Ok(value) => cells.push(value),
                    Err(fault) => failure = Some(fault),
                }
            }
            eval.group = before;
            if let Some(fault) = failure {
                return Err(fault);
            }
            lines.push(cells.into());
        }
        Ok(Rel::new(columns, lines).into())
    }),
    table("INTERSECT", 2, 2, |eval, a| compared(eval, a, true)),
    table("NATURALINNERJOIN", 2, 2, |eval, a| natural(eval, a, false)),
    table("NATURALLEFTOUTERJOIN", 2, 2, |eval, a| {
        natural(eval, a, true)
    }),
    table("ROW", 2, ANY, |eval, a| {
        let mut columns = Vec::new();
        let mut cells = Vec::new();
        for (name, node) in named(eval, a, 0)? {
            columns.push(header(&name));
            cells.push(eval.value(node)?);
        }
        Ok(Rel::new(columns, vec![cells.into()]).into())
    }),
    table("SELECTCOLUMNS", 2, ANY, |eval, a| {
        let rel = a.table(0, eval)?;
        // Имя перед столбцом можно опустить.
        let mut chosen: Vec<(Header, &Node)> = Vec::new();
        let mut at = 1;
        while at < a.len() {
            let node = a.need(at)?;
            if let Node::Column { place, name, table } = node {
                chosen.push((
                    Header {
                        table: table.clone(),
                        name: name.clone(),
                        place: *place,
                    },
                    node,
                ));
                at += 1;
                continue;
            }
            let name = a.name(at, eval)?;
            let node = a.need(at + 1)?;
            chosen.push((
                Header {
                    place: node.place(),
                    ..header(&name)
                },
                node,
            ));
            at += 2;
        }
        let mut lines: Vec<Line> = Vec::with_capacity(rel.len());
        eval.spend(rel.len() * chosen.len())?;
        eval.each(&rel, |eval, _| {
            let cells: Result<Vec<Scalar>, Fault> =
                chosen.iter().map(|(_, node)| eval.value(node)).collect();
            lines.push(cells?.into());
            Ok(())
        })?;
        let columns = chosen.into_iter().map(|(own, _)| own).collect();
        Ok(Rel::new(columns, lines).into())
    }),
    table("SUMMARIZE", 1, ANY, summarize),
    table("SUMMARIZECOLUMNS", 1, ANY, summarize_columns),
    table("TOPN", 2, ANY, |eval, a| {
        let count = a.number_or(0, eval, 0.0)?.max(0.0) as usize;
        let rel = a.table(1, eval)?;
        let order = sort_keys(eval, a, 2)?;
        let keys = key_values(eval, &rel, &order)?;
        let mut places: Vec<usize> = (0..rel.len()).collect();
        places.sort_by(|a, b| compare(&keys[*a], &keys[*b], &order).then(a.cmp(b)));
        // Строки, равные последней, тоже входят.
        let mut end = count.min(places.len());
        while end > 0
            && end < places.len()
            && !order.is_empty()
            && compare(&keys[places[end - 1]], &keys[places[end]], &order).is_eq()
        {
            end += 1;
        }
        places.truncate(end);
        Ok(rel.pick(&places).into())
    }),
    table("UNION", 2, ANY, |eval, a| {
        let first = a.table(0, eval)?;
        let mut lines = first.all_lines(eval.data);
        for at in 1..a.len() {
            let next = a.table(at, eval)?;
            if next.columns.len() != first.columns.len() {
                return Err(wrong_width(next.columns.len(), first.columns.len()));
            }
            eval.spend(next.len() * next.columns.len())?;
            lines.extend(next.all_lines(eval.data));
        }
        Ok(Rel::new(first.columns.to_vec(), lines).into())
    }),
    plain("IGNORE", 1, 1, |eval, a| eval.eval(a.need(0)?)),
    plain("CONTAINSROW", 2, ANY, |eval, a| {
        let rel = a.table(0, eval)?;
        let mut wanted = Vec::new();
        for at in 1..a.len() {
            wanted.push(a.value(at, eval)?);
        }
        if wanted.len() != rel.columns.len() {
            return Err(wrong_width(wanted.len(), rel.columns.len()));
        }
        let wanted = line_key(&wanted);
        let found = (0..rel.len()).any(|at| line_key(&rel.line(eval.data, at)) == wanted);
        super::logical(found)
    }),
    plain("CONTAINS", 3, ANY, |eval, a| {
        let rel = a.table(0, eval)?;
        let mut wanted = Vec::new();
        for at in (1..a.len()).step_by(2) {
            let place = positions(&rel, &a[at..=at])?[0];
            wanted.push((place, a.value(at + 1, eval)?));
        }
        let found = (0..rel.len()).any(|at| {
            wanted
                .iter()
                .all(|(column, value)| rel.cell(eval.data, at, *column).identical(value))
        });
        super::logical(found)
    }),
    plain("ROWNUMBER", 1, ANY, |eval, a| {
        // Номер текущей строки в таблице по заданному порядку.
        let rel = a.table(0, eval)?;
        let order = sort_keys(eval, a, 1)?;
        let places = ordered(eval, &rel, &order)?;
        for (number_of, at) in places.iter().enumerate() {
            let line = rel.line(eval.data, *at);
            let is_current = rel.columns.iter().zip(line.iter()).all(|(own, value)| {
                eval.column(own.place, own.table.as_deref(), &own.name, 0)
                    .is_ok_and(|current| current.identical(value))
            });
            if is_current {
                return number(number_of as f64 + 1.0);
            }
        }
        super::blank()
    }),
];

/// Пары «имя, выражение» до конца аргументов.
fn named<'n>(
    eval: &mut Eval<'_>,
    a: &'n [Option<Node>],
    start: usize,
) -> Result<Vec<(String, &'n Node)>, Fault> {
    (start..a.len())
        .step_by(2)
        .map(|at| Ok((a.name(at, eval)?, a.need(at + 1)?)))
        .collect()
}

fn extended(eval: &mut Eval<'_>, rel: &Rel, added: &[(String, &Node)]) -> Result<Vec<Line>, Fault> {
    eval.spend(rel.len() * (rel.columns.len() + added.len()))?;
    let mut lines: Vec<Line> = Vec::with_capacity(rel.len());
    eval.each(rel, |eval, at| {
        let mut cells = rel.line(eval.data, at).to_vec();
        for (_, node) in added {
            cells.push(eval.value(node)?);
        }
        lines.push(cells.into());
        Ok(())
    })?;
    Ok(lines)
}

/// Номера столбцов таблицы по ссылкам.
fn positions(rel: &Rel, nodes: &[Option<Node>]) -> Result<Vec<usize>, Fault> {
    nodes
        .iter()
        .flatten()
        .map(|node| {
            let Node::Column { place, name, .. } = node else {
                return Err(Fault::new(
                    "нужен столбец",
                    "a column reference is required",
                ));
            };
            rel.columns
                .iter()
                .position(|own| match place {
                    Some(place) => own.place == Some(*place),
                    None => crate::definition::same(&own.name, name),
                })
                .ok_or_else(|| {
                    Fault::new(
                        format!("в таблице нет столбца {name}"),
                        format!("the table has no column {name}"),
                    )
                })
        })
        .collect()
}

/// Группы строк по выбранным столбцам в порядке появления.
fn grouped(eval: &Eval<'_>, rel: &Rel, keys: &[usize]) -> (Vec<Line>, Vec<Vec<usize>>) {
    let mut index: HashMap<Vec<Key>, usize> = HashMap::new();
    let (mut order, mut groups): (Vec<Line>, Vec<Vec<usize>>) = (Vec::new(), Vec::new());
    for at in 0..rel.len() {
        let line: Vec<Scalar> = keys
            .iter()
            .map(|column| rel.cell(eval.data, at, *column))
            .collect();
        let place = *index.entry(line_key(&line)).or_insert(groups.len());
        if place == groups.len() {
            order.push(line.into());
            groups.push(Vec::new());
        }
        groups[place].push(at);
    }
    (order, groups)
}

fn crossed(eval: &mut Eval<'_>, left: &Rel, right: &Rel) -> Result<Rel, Fault> {
    let width = left.columns.len() + right.columns.len();
    eval.spend(left.len().saturating_mul(right.len()).saturating_mul(width))?;
    let others = right.all_lines(eval.data);
    let mut lines = Vec::with_capacity(left.len() * right.len());
    for own in left.all_lines(eval.data) {
        for other in &others {
            lines.push(own.iter().chain(other.iter()).cloned().collect());
        }
    }
    let columns = left.columns.iter().chain(right.columns.iter());
    Ok(Rel::new(columns.cloned().collect(), lines))
}

fn compared(eval: &mut Eval<'_>, a: &[Option<Node>], keeps: bool) -> Out {
    let (left, right) = (a.table(0, eval)?, a.table(1, eval)?);
    if left.columns.len() != right.columns.len() {
        return Err(wrong_width(right.columns.len(), left.columns.len()));
    }
    let known: std::collections::HashSet<Vec<Key>> = (0..right.len())
        .map(|at| line_key(&right.line(eval.data, at)))
        .collect();
    let kept: Vec<usize> = (0..left.len())
        .filter(|at| known.contains(&line_key(&left.line(eval.data, *at))) == keeps)
        .collect();
    Ok(left.pick(&kept).into())
}

/// Для каждой строки первой таблицы вычисляет вторую в её контексте строки.
fn generate(eval: &mut Eval<'_>, a: &[Option<Node>], is_outer: bool) -> Out {
    let left = a.table(0, eval)?;
    let node = a.need(1)?;
    let mut columns = None;
    let mut lines: Vec<Line> = Vec::new();
    eval.each(&left, |eval, at| {
        let right = eval.table(node)?;
        let own = left.line(eval.data, at);
        eval.spend(right.len() * (own.len() + right.columns.len()))?;
        columns.get_or_insert_with(|| right.columns.clone());
        for other in right.all_lines(eval.data) {
            lines.push(own.iter().chain(other.iter()).cloned().collect());
        }
        if right.len() == 0 && is_outer {
            let blanks = std::iter::repeat_n(Scalar::Blank, right.columns.len());
            lines.push(own.iter().cloned().chain(blanks).collect());
        }
        Ok(())
    })?;
    let extra = columns.unwrap_or_else(|| Rc::from([]));
    let columns = left.columns.iter().chain(extra.iter()).cloned().collect();
    Ok(Rel::new(columns, lines).into())
}

/// Соединение по столбцам с общими именами.
fn natural(eval: &mut Eval<'_>, a: &[Option<Node>], is_outer: bool) -> Out {
    let (left, right) = (a.table(0, eval)?, a.table(1, eval)?);
    let shared: Vec<(usize, usize)> = left
        .columns
        .iter()
        .enumerate()
        .filter_map(|(at, own)| {
            let other = right
                .columns
                .iter()
                .position(|other| crate::definition::same(&own.name, &other.name))?;
            Some((at, other))
        })
        .collect();
    if shared.is_empty() {
        return Err(Fault::new(
            "у таблиц нет общих столбцов",
            "no common join columns detected",
        ));
    }
    let extra: Vec<usize> = (0..right.columns.len())
        .filter(|at| !shared.iter().any(|(_, other)| other == at))
        .collect();
    let keys: Vec<usize> = shared.iter().map(|(_, at)| *at).collect();
    let (order, groups) = grouped(eval, &right, &keys);
    let index: HashMap<Vec<Key>, Vec<usize>> = order
        .iter()
        .map(|line| line_key(line))
        .zip(groups)
        .collect();
    let mut lines: Vec<Line> = Vec::new();
    for line in left.all_lines(eval.data) {
        let key: Vec<Key> = shared.iter().map(|(at, _)| line[*at].key()).collect();
        let found = index.get(&key);
        for other in found.into_iter().flatten() {
            let cells = extra.iter().map(|at| right.cell(eval.data, *other, *at));
            lines.push(line.iter().cloned().chain(cells).collect());
        }
        if found.is_none() && is_outer {
            let blanks = std::iter::repeat_n(Scalar::Blank, extra.len());
            lines.push(line.iter().cloned().chain(blanks).collect());
        }
        eval.spend(line.len())?;
    }
    let columns = left.columns.iter().cloned();
    let columns = columns.chain(extra.iter().map(|at| right.columns[*at].clone()));
    Ok(Rel::new(columns.collect(), lines).into())
}

/// Столбцы группировки могут быть из справочников таблицы.
fn summarize(eval: &mut Eval<'_>, a: &[Option<Node>]) -> Out {
    let split = a
        .iter()
        .skip(1)
        .position(|own| !matches!(own, Some(Node::Column { .. })))
        .map_or(a.len(), |at| at + 1);
    let rel = a.table(0, eval)?;
    let places: Vec<Option<Place>> = a[1..split]
        .iter()
        .map(|own| own.as_ref().and_then(Node::place))
        .collect();
    let (columns, order): (Vec<Header>, Vec<Line>) = match &rel.lines {
        crate::eval::Lines::Base { table, rows } => {
            let mut wanted = Vec::with_capacity(places.len());
            for place in &places {
                let place = place.filter(|own| eval.context.routes.path(*table, own.0).is_some());
                wanted.push(place.ok_or_else(|| {
                    Fault::new(
                        "столбец SUMMARIZE не связан с таблицей",
                        "the column in SUMMARIZE is not related to the table",
                    )
                })?);
            }
            let mut seen = std::collections::HashSet::new();
            let mut lines: Vec<Line> = Vec::new();
            for row in rows.iter() {
                let codes: Vec<u32> = wanted
                    .iter()
                    .map(|place| eval.context.code(eval.data, *table, *row, *place))
                    .collect();
                if !seen.contains(&codes) {
                    let cells = wanted.iter().zip(&codes).map(|(place, code)| {
                        eval.data.column(*place).values[*code as usize].clone()
                    });
                    lines.push(cells.collect());
                    seen.insert(codes);
                }
            }
            (
                wanted.iter().map(|own| own_header(eval, *own)).collect(),
                lines,
            )
        }
        _ => {
            let keys = positions(&rel, &a[1..split])?;
            let columns = keys.iter().map(|at| rel.columns[*at].clone()).collect();
            (columns, grouped(eval, &rel, &keys).0)
        }
    };
    let groups = Rel::new(columns, order);
    let added = named(eval, a, split)?;
    if added.is_empty() {
        return Ok(groups.into());
    }
    // Выражения считаются в фильтре своей группы.
    let mut lines: Vec<Line> = Vec::with_capacity(groups.len());
    eval.each(&groups, |eval, at| {
        let context = eval.transition();
        let mut cells = groups.line(eval.data, at).to_vec();
        eval.within(context, |eval| {
            for (_, node) in &added {
                cells.push(eval.value(node)?);
            }
            Ok(())
        })?;
        lines.push(cells.into());
        Ok(())
    })?;
    let mut columns = groups.columns.to_vec();
    columns.extend(added.iter().map(|(name, _)| header(name)));
    Ok(Rel::new(columns, lines).into())
}

fn own_header(eval: &Eval<'_>, place: Place) -> Header {
    Header {
        table: Some(eval.data.tables[place.0].name.clone()),
        name: eval.data.column(place).name.clone(),
        place: Some(place),
    }
}

/// Группы по столбцам разных таблиц, отборы и меры. Строки, где все меры
/// пусты, не выводятся.
fn summarize_columns(eval: &mut Eval<'_>, a: &[Option<Node>]) -> Out {
    let mut groups: Vec<Place> = Vec::new();
    let mut at = 0;
    while let Some(Node::Column {
        place: Some(place), ..
    }) = a.node(at)
    {
        groups.push(*place);
        at += 1;
    }
    // Таблицы между столбцами и мерами — отборы.
    let mut filters = Vec::new();
    while let Some(node) = a.node(at).filter(|own| own.is_table()) {
        let rel = eval.table(node)?;
        filters.extend(eval.table_filter(&rel));
        at += 1;
    }
    let added = named(eval, a, at)?;
    let mut all = eval.context.filters.clone();
    all.extend(filters);
    let context = Rc::new(eval.context.with(all));
    let rel = eval.within(context.clone(), |eval| group_rows(eval, &context, &groups))?;
    let mut columns = rel.columns.to_vec();
    columns.extend(added.iter().map(|(name, _)| header(name)));
    let scope = std::mem::replace(&mut eval.scope, groups);
    let mut lines: Vec<Line> = Vec::new();
    let result = eval.within(context, |eval| {
        eval.each(&rel, |eval, at| {
            let mut cells = rel.line(eval.data, at).to_vec();
            let context = eval.transition();
            let width = cells.len();
            eval.within(context, |eval| {
                for (_, node) in &added {
                    cells.push(eval.value(node)?);
                }
                Ok(())
            })?;
            if added.is_empty() || cells[width..].iter().any(|own| !own.is_blank()) {
                eval.spend(cells.len())?;
                lines.push(cells.into());
            }
            Ok(())
        })
    });
    eval.scope = scope;
    result?;
    Ok(Rel::new(columns, lines).into())
}

/// Существующие сочетания внутри таблицы и все сочетания между таблицами.
fn group_rows(eval: &mut Eval<'_>, context: &Context, groups: &[Place]) -> Result<Rel, Fault> {
    let mut tables: Vec<usize> = Vec::new();
    for place in groups {
        if !tables.contains(&place.0) {
            tables.push(place.0);
        }
    }
    let mut output = Rel::new(Vec::new(), vec![Rc::from([])]);
    for table in tables {
        let own: Vec<Place> = groups
            .iter()
            .copied()
            .filter(|own| own.0 == table)
            .collect();
        let next = combinations_in(eval, context, &own, true);
        output = crossed(eval, &output, &next)?;
    }
    // Порядок столбцов — как в вызове.
    let order: Vec<usize> = groups
        .iter()
        .filter_map(|place| {
            output
                .columns
                .iter()
                .position(|own| own.place == Some(*place))
        })
        .collect();
    let lines = output
        .all_lines(eval.data)
        .iter()
        .map(|line| order.iter().map(|at| line[*at].clone()).collect())
        .collect();
    let columns = order.iter().map(|at| output.columns[*at].clone()).collect();
    Ok(Rel::new(columns, lines))
}

/// Ключ сортировки и направление.
pub(super) type SortKey<'n> = (&'n Node, bool);

/// Пары «выражение, направление» до конца аргументов.
pub(super) fn sort_keys<'n>(
    eval: &mut Eval<'_>,
    a: &'n [Option<Node>],
    start: usize,
) -> Result<Vec<SortKey<'n>>, Fault> {
    let mut output = Vec::new();
    let mut at = start;
    while let Some(node) = a.node(at) {
        // У CONCATENATEX порядок по умолчанию возрастающий, у TOPN убывающий.
        let is_ascending = match a.get(at + 1) {
            Some(Some(_)) => super::aggregate::is_ascending(a, at + 1, eval)?,
            _ => start == 3,
        };
        output.push((node, is_ascending));
        at += 2;
    }
    Ok(output)
}

fn key_values(
    eval: &mut Eval<'_>,
    rel: &Rel,
    order: &[SortKey<'_>],
) -> Result<Vec<Vec<Scalar>>, Fault> {
    let mut keys = Vec::with_capacity(rel.len());
    eval.each(rel, |eval, _| {
        let own: Result<Vec<Scalar>, Fault> =
            order.iter().map(|(node, _)| eval.value(node)).collect();
        keys.push(own?);
        Ok(())
    })?;
    Ok(keys)
}

fn compare(a: &[Scalar], b: &[Scalar], order: &[SortKey<'_>]) -> std::cmp::Ordering {
    for ((a, b), (_, is_ascending)) in a.iter().zip(b).zip(order) {
        let found = a.rank(b);
        if found.is_ne() {
            return if *is_ascending {
                found
            } else {
                found.reverse()
            };
        }
    }
    std::cmp::Ordering::Equal
}

pub(super) fn ordered(
    eval: &mut Eval<'_>,
    rel: &Rel,
    order: &[SortKey<'_>],
) -> Result<Vec<usize>, Fault> {
    let keys = key_values(eval, rel, order)?;
    let mut places: Vec<usize> = (0..rel.len()).collect();
    places.sort_by(|a, b| compare(&keys[*a], &keys[*b], order).then(a.cmp(b)));
    Ok(places)
}
