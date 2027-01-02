//! Оконные функции: соседняя строка, окно строк, место и номер в порядке.
//!
//! Текущая строка определяется по столбцам таблицы: значение берётся из строки
//! перебора, а если её нет — из отбора, когда он оставил одно значение. Столбец
//! без единственного значения строку не уточняет, и ответы для всех подходящих
//! строк объединяются. Так считает и Power Pivot в строке общего итога.

use std::cmp::Ordering;
use std::collections::{BTreeSet, HashMap};

use super::{ANY, Arguments, Function, number, plain, table};
use crate::eval::{Eval, Node, Out, Rel, combinations_in};
use crate::fault::Fault;
use crate::scalar::{Key, Scalar};

pub(super) static TABLE: &[Function] = &[
    table("INDEX", 1, ANY, |eval, a| {
        let position = whole(a.value(0, eval)?.number_or_zero()?);
        rows(eval, &a[1..], |_, count| {
            let at = match position {
                0 => return None,
                own if own > 0 => own - 1,
                own => count + own,
            };
            Some((at, at))
        })
    }),
    table("OFFSET", 1, ANY, |eval, a| {
        let delta = whole(a.value(0, eval)?.number_or_zero()?);
        rows(eval, &a[1..], |at, _| {
            let at = at.saturating_add(delta);
            Some((at, at))
        })
    }),
    table("WINDOW", 2, ANY, |eval, a| {
        let mut rest = a;
        let from = bound(eval, &mut rest)?;
        let to = bound(eval, &mut rest)?;
        let place = |(number, is_absolute): (i64, bool), at: i64, count: i64| match is_absolute {
            false => at.saturating_add(number),
            true if number > 0 => number - 1,
            true => count.saturating_add(number),
        };
        rows(eval, rest, |at, count| {
            Some((place(from, at, count), place(to, at, count)))
        })
    }),
    plain("RANK", 0, ANY, |eval, a| {
        let first = a.first().and_then(Option::as_ref).and_then(Node::word);
        let is_dense = first == Some("DENSE");
        let rest = match first {
            Some("DENSE" | "SKIP") => &a[1..],
            _ => a,
        };
        let frame = Frame::new(eval, rest)?;
        let Some((part, at)) = frame.only_current(eval) else {
            return super::blank();
        };
        let own = part[at];
        let before = part[..at]
            .iter()
            .filter(|other| frame.order(**other, own).is_lt());
        if !is_dense {
            return number(before.count() as f64 + 1.0);
        }
        // Строки упорядочены, поэтому новый ключ виден по соседу.
        let mut rank = 1;
        for pair in part[..=at].windows(2) {
            rank += usize::from(frame.order(pair[0], pair[1]).is_ne());
        }
        number(rank as f64)
    }),
    plain("ROWNUMBER", 0, ANY, |eval, a| {
        let frame = Frame::new(eval, a)?;
        match frame.only_current(eval) {
            Some((_, at)) => number(at as f64 + 1.0),
            None => super::blank(),
        }
    }),
    plain("ORDERBY", 0, ANY, |_, _| Err(misplaced("ORDERBY"))),
    plain("PARTITIONBY", 0, ANY, |_, _| Err(misplaced("PARTITIONBY"))),
    plain("MATCHBY", 0, ANY, |_, _| Err(misplaced("MATCHBY"))),
];

fn misplaced(name: &str) -> Fault {
    Fault::new(
        format!("{name} допустима только внутри оконной функции"),
        format!("{name} can only be used inside a window function"),
    )
}

fn whole(number: f64) -> i64 {
    number.trunc() as i64
}

/// Край окна и признак `ABS`. Прочитанные аргументы убираются из списка.
fn bound(eval: &mut Eval<'_>, rest: &mut &[Option<Node>]) -> Result<(i64, bool), Fault> {
    if rest.is_empty() {
        return Err(Fault::new(
            "WINDOW: укажите начало и конец окна",
            "WINDOW expects the start and the end of the window",
        ));
    }
    let number = whole(rest.value(0, eval)?.number_or_zero()?);
    *rest = &rest[1..];
    let word = rest.first().and_then(Option::as_ref).and_then(Node::word);
    let is_absolute = word == Some("ABS");
    if is_absolute || word == Some("REL") {
        *rest = &rest[1..];
    }
    Ok((number, is_absolute))
}

/// Строки таблицы, которые окно выбирает для каждой текущей строки. `bounds`
/// получает место строки в группе и размер группы, а возвращает края окна.
fn rows(
    eval: &mut Eval<'_>,
    arguments: &[Option<Node>],
    bounds: impl Fn(i64, i64) -> Option<(i64, i64)>,
) -> Out {
    let frame = Frame::new(eval, arguments)?;
    let current = frame.current(eval);
    let mut chosen = BTreeSet::new();
    for (group, part) in frame.parts.iter().enumerate() {
        let count = part.len() as i64;
        for (at, row) in part.iter().enumerate() {
            if !current[*row] {
                continue;
            }
            let Some((from, to)) = bounds(at as i64, count) else {
                continue;
            };
            let (from, to) = (from.max(0), to.min(count - 1));
            if from > to {
                continue;
            }
            eval.spend((to - from + 1) as usize)?;
            chosen.extend((from..=to).map(|place| (group, place as usize)));
        }
    }
    let places: Vec<usize> = chosen
        .into_iter()
        .map(|(group, place)| frame.parts[group][place])
        .collect();
    Ok(frame.rel.pick(&places).into())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Blanks {
    /// Пустое значение меньше остальных.
    Default,
    First,
    Last,
}

/// Таблица, разбитая на группы и упорядоченная внутри них.
struct Frame {
    rel: Rel,
    /// Номера строк каждой группы по порядку.
    parts: Vec<Vec<usize>>,
    /// Ключи порядка каждой строки.
    keys: Vec<Vec<Scalar>>,
    descending: Vec<bool>,
    blanks: Blanks,
}

impl Frame {
    fn new(eval: &mut Eval<'_>, arguments: &[Option<Node>]) -> Result<Self, Fault> {
        let mut relation = None;
        let (mut order, mut partition): (&[Option<Node>], &[Option<Node>]) = (&[], &[]);
        let mut blanks = Blanks::Default;
        for node in arguments.iter().flatten() {
            match node {
                Node::Call(own, inner) if own.name == "ORDERBY" => order = inner,
                Node::Call(own, inner) if own.name == "PARTITIONBY" => partition = inner,
                // Строка и так ищется по всем столбцам таблицы.
                Node::Call(own, _) if own.name == "MATCHBY" => {}
                Node::Word(word) => {
                    blanks = match &**word {
                        "DEFAULT" => Blanks::Default,
                        "FIRST" => Blanks::First,
                        "LAST" => Blanks::Last,
                        // Сброс нужен только визуальным вычислениям отчёта.
                        "NONE" => blanks,
                        other => {
                            return Err(Fault::new(
                                format!("слово {other} здесь не подходит"),
                                format!("the keyword {other} is not expected here"),
                            ));
                        }
                    };
                }
                other if relation.is_none() => relation = Some(other),
                _ => {
                    return Err(Fault::new(
                        "у оконной функции лишний аргумент",
                        "the window function has an extra argument",
                    ));
                }
            }
        }
        let (order, descending) = ordering(order)?;
        let rel = match relation {
            Some(node) => (*eval.table(node)?).clone(),
            None => own_columns(eval, &order, partition)?,
        };
        eval.spend(rel.len().saturating_mul(order.len() + 1))?;
        let mut keys = vec![Vec::with_capacity(order.len()); rel.len()];
        eval.each(&rel, |eval, at| {
            for node in &order {
                keys[at].push(eval.value(node)?);
            }
            Ok(())
        })?;
        let groups = super::tables::positions(&rel, partition)?;
        let mut index: HashMap<Vec<Key>, usize> = HashMap::new();
        let mut parts: Vec<Vec<usize>> = Vec::new();
        for at in 0..rel.len() {
            let key = groups
                .iter()
                .map(|column| rel.cell(eval.data, at, *column).key())
                .collect();
            let place = *index.entry(key).or_insert(parts.len());
            if place == parts.len() {
                parts.push(Vec::new());
            }
            parts[place].push(at);
        }
        let mut frame = Self {
            rel,
            parts: Vec::new(),
            keys,
            descending,
            blanks,
        };
        // Равные по порядку строки различаются остальными столбцами, чтобы
        // ответ не зависел от порядка в источнике.
        let lines = frame.rel.all_lines(eval.data);
        for part in &mut parts {
            part.sort_by(|a, b| {
                frame.order(*a, *b).then_with(|| {
                    let mut pairs = lines[*a].iter().zip(lines[*b].iter());
                    pairs
                        .find_map(|(a, b)| Some(a.rank(b)).filter(|own| own.is_ne()))
                        .unwrap_or(Ordering::Equal)
                })
            });
        }
        frame.parts = parts;
        Ok(frame)
    }

    fn order(&self, a: usize, b: usize) -> Ordering {
        let pairs = self.keys[a].iter().zip(&self.keys[b]);
        for ((a, b), is_descending) in pairs.zip(&self.descending) {
            let order = match (self.blanks, a.is_blank(), b.is_blank()) {
                (Blanks::First, true, false) | (Blanks::Last, false, true) => {
                    return Ordering::Less;
                }
                (Blanks::First, false, true) | (Blanks::Last, true, false) => {
                    return Ordering::Greater;
                }
                _ if *is_descending => b.rank(a),
                _ => a.rank(b),
            };
            if order.is_ne() {
                return order;
            }
        }
        Ordering::Equal
    }

    /// Строки, на которые указывает внешний контекст.
    fn current(&self, eval: &Eval<'_>) -> Vec<bool> {
        let mut output = vec![true; self.rel.len()];
        for (at, own) in self.rel.columns.iter().enumerate() {
            let from_row = eval.column(own.place, own.table.as_deref(), &own.name, 0);
            let value = from_row.ok().or_else(|| {
                let place = own.place?;
                let codes = eval.context.values(eval.data, place, true);
                let [code] = codes[..] else { return None };
                Some(eval.data.column(place).values[code as usize].clone())
            });
            let Some(value) = value else { continue };
            let key = value.key();
            for (row, fits) in output.iter_mut().enumerate() {
                *fits = *fits && self.rel.cell(eval.data, row, at).key() == key;
            }
        }
        output
    }

    /// Группа и место единственной текущей строки.
    fn only_current(&self, eval: &Eval<'_>) -> Option<(&[usize], usize)> {
        let current = self.current(eval);
        let mut found = self.parts.iter().flat_map(|part| {
            let places = part.iter().enumerate();
            places
                .filter(|(_, row)| current[**row])
                .map(|(at, _)| (part.as_slice(), at))
        });
        let first = found.next()?;
        found.next().is_none().then_some(first)
    }
}

/// Выражения ORDERBY и направление каждого.
fn ordering(nodes: &[Option<Node>]) -> Result<(Vec<&Node>, Vec<bool>), Fault> {
    let (mut order, mut descending) = (Vec::new(), Vec::new());
    for node in nodes.iter().flatten() {
        match node {
            Node::Word(word) => {
                let last = descending.last_mut().ok_or_else(|| misplaced(word))?;
                *last = match &**word {
                    "ASC" => false,
                    "DESC" => true,
                    other => return Err(misplaced(other)),
                };
            }
            other => {
                order.push(other);
                descending.push(false);
            }
        }
    }
    Ok((order, descending))
}

/// Таблица по умолчанию: столбцы порядка и групп с отбором всего запроса.
fn own_columns(
    eval: &mut Eval<'_>,
    order: &[&Node],
    partition: &[Option<Node>],
) -> Result<Rel, Fault> {
    let mut places = Vec::new();
    for node in partition.iter().flatten().chain(order.iter().copied()) {
        node.columns(&mut places);
    }
    let Some(first) = places.first() else {
        return Err(Fault::new(
            "укажите таблицу или столбцы в ORDERBY",
            "specify a table or the columns in ORDERBY",
        ));
    };
    if places.iter().any(|own| own.0 != first.0) {
        return Err(Fault::new(
            "столбцы ORDERBY и PARTITIONBY из разных таблиц, укажите таблицу явно",
            "the ORDERBY and PARTITIONBY columns come from different tables, specify the relation",
        ));
    }
    let context = eval.selected.clone();
    Ok(combinations_in(eval, &context, &places, false))
}
