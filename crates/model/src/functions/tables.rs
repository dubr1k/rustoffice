//! Функции, которые строят таблицы.

use std::collections::HashMap;
use std::rc::Rc;

use super::{ANY, Arguments, Function, plain, table};
use crate::eval::{Eval, Header, Line, Node, Out, Rel, header, line_key, wrong_width};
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
    table("SAMPLE", 2, ANY, |eval, a| {
        let count = a.number_or(0, eval, 0.0)?.max(0.0) as usize;
        let rel = a.table(1, eval)?;
        let order = sort_keys(eval, a, 2)?;
        let places = ordered(eval, &rel, &order)?;
        if count >= places.len() {
            return Ok(rel.pick(&places).into());
        }
        // Строки берутся через равные промежутки, первая и последняя входят.
        let step = match count {
            0 | 1 => 0.0,
            count => (places.len() - 1) as f64 / (count - 1) as f64,
        };
        let chosen = (0..count).map(|at| places[(at as f64 * step).round() as usize]);
        Ok(rel.pick(&chosen.collect::<Vec<_>>()).into())
    }),
    table("SUBSTITUTEWITHINDEX", 4, ANY, |eval, a| {
        let rel = a.table(0, eval)?;
        let name = a.name(1, eval)?;
        let other = a.table(2, eval)?;
        let order = sort_keys(eval, a, 3)?;
        let places = ordered(eval, &other, &order)?;
        let shared = shared_columns(&rel, &other)?;
        let key = |line: &Line, columns: &mut dyn Iterator<Item = usize>| -> Vec<Key> {
            columns.map(|at| line[at].key()).collect()
        };
        let mut index: HashMap<Vec<Key>, usize> = HashMap::new();
        for (number, at) in places.iter().enumerate() {
            let line = other.line(eval.data, *at);
            let own = key(&line, &mut shared.iter().map(|(_, at)| *at));
            index.entry(own).or_insert(number);
        }
        let kept: Vec<usize> = (0..rel.columns.len())
            .filter(|at| !shared.iter().any(|(own, _)| own == at))
            .collect();
        eval.spend(rel.len() * (kept.len() + 1))?;
        let lines = rel.all_lines(eval.data);
        let lines = lines.iter().map(|line| {
            let own = key(line, &mut shared.iter().map(|(at, _)| *at));
            let number = index.get(&own).map(|at| Scalar::Number(*at as f64));
            let cells = kept.iter().map(|at| line[*at].clone());
            cells.chain([number.unwrap_or(Scalar::Blank)]).collect()
        });
        let mut columns: Vec<Header> = kept.iter().map(|at| rel.columns[*at].clone()).collect();
        columns.push(header(&name));
        Ok(Rel::new(columns, lines.collect()).into())
    }),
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
];

/// Пары «имя, выражение» до конца аргументов.
pub(super) fn named<'n>(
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
pub(super) fn positions(rel: &Rel, nodes: &[Option<Node>]) -> Result<Vec<usize>, Fault> {
    nodes
        .iter()
        .flatten()
        .map(|node| position(rel, node))
        .collect()
}

pub(super) fn position(rel: &Rel, node: &Node) -> Result<usize, Fault> {
    let Node::Column { place, name, .. } = node else {
        return Err(Fault::new(
            "нужен столбец",
            "a column reference is required",
        ));
    };
    let mut columns = rel.columns.iter();
    let found = columns.position(|own| match place {
        Some(place) => own.place == Some(*place),
        None => crate::definition::same(&own.name, name),
    });
    found.ok_or_else(|| {
        Fault::new(
            format!("в таблице нет столбца {name}"),
            format!("the table has no column {name}"),
        )
    })
}

/// Группы строк по выбранным столбцам в порядке появления.
pub(super) fn grouped(eval: &Eval<'_>, rel: &Rel, keys: &[usize]) -> (Vec<Line>, Vec<Vec<usize>>) {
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

pub(super) fn crossed(eval: &mut Eval<'_>, left: &Rel, right: &Rel) -> Result<Rel, Fault> {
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

/// Пары номеров столбцов с общими именами.
fn shared_columns(left: &Rel, right: &Rel) -> Result<Vec<(usize, usize)>, Fault> {
    let columns = left.columns.iter().enumerate();
    let shared: Vec<(usize, usize)> = columns
        .filter_map(|(at, own)| {
            let mut others = right.columns.iter();
            let other = others.position(|other| crate::definition::same(&own.name, &other.name))?;
            Some((at, other))
        })
        .collect();
    if shared.is_empty() {
        return Err(Fault::new(
            "у таблиц нет общих столбцов",
            "no common join columns detected",
        ));
    }
    Ok(shared)
}

/// Соединение по столбцам с общими именами.
fn natural(eval: &mut Eval<'_>, a: &[Option<Node>], is_outer: bool) -> Out {
    let (left, right) = (a.table(0, eval)?, a.table(1, eval)?);
    let shared = shared_columns(&left, &right)?;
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
