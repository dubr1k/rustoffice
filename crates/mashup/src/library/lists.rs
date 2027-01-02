use std::sync::Arc;

use super::criteria::{Equation, Index, keys, sort};
use super::{ANY, Arguments, Row, values_of};
use crate::eval::{Eval, arithmetic, contained, logical};
use crate::fault::Fault;
use crate::moment::{TICKS_PER_DAY, split_moment};
use crate::syntax::Binary;
use crate::value::{Cell, Value};

pub(super) const TABLE: &[Row] = &[
    ("List.Accumulate", 3, 3, |e, a| {
        let mut state = a.at(1).clone();
        for item in a.list(0)?.iter() {
            state = e.call(a.at(2), &[state, item.clone()?])?;
        }
        Ok(state)
    }),
    ("List.AllTrue", 1, 1, |_, a| {
        let mut all = true;
        for item in a.list(0)?.iter() {
            all &= logical(&item.clone()?)?;
        }
        Ok(Value::Logical(all))
    }),
    ("List.Alternate", 2, 4, |_, a| {
        let (skip, take) = (a.count(1)?, a.count_or(2, 0)?);
        let offset = a.count_or(3, 0)?;
        let items = a.list(0)?;
        let cycle = skip + take;
        Ok(Value::List(
            items
                .iter()
                .enumerate()
                .filter(|(at, _)| {
                    *at < offset
                        || (take > 0 && (*at - offset) % cycle >= skip)
                        || (take == 0 && *at >= offset + skip)
                })
                .map(|(_, item)| item.clone())
                .collect(),
        ))
    }),
    ("List.AnyTrue", 1, 1, |_, a| {
        let mut any = false;
        for item in a.list(0)?.iter() {
            any |= logical(&item.clone()?)?;
        }
        Ok(Value::Logical(any))
    }),
    ("List.Average", 1, 2, |_, a| average(a.list(0)?)),
    ("List.Buffer", 1, 2, |_, a| {
        Ok(Value::List(a.list(0)?.clone()))
    }),
    ("List.Combine", 1, 1, |e, a| {
        let mut output = Vec::new();
        for item in a.list(0)?.iter() {
            match item.clone()? {
                Value::List(items) => {
                    e.spend(items.len())?;
                    output.extend(items.iter().cloned());
                }
                other => return Err(super::wrong_type(&other, "list")),
            }
        }
        Ok(Value::List(output.into()))
    }),
    ("List.Contains", 2, 3, |e, a| {
        contains(e, a, std::slice::from_ref(a.at(1)), false)
    }),
    ("List.ContainsAll", 2, 3, |e, a| {
        let wanted = values_of(a.list(1)?)?;
        contains(e, a, &wanted, true)
    }),
    ("List.ContainsAny", 2, 3, |e, a| {
        let wanted = values_of(a.list(1)?)?;
        contains(e, a, &wanted, false)
    }),
    ("List.Count", 1, 1, |_, a| {
        Ok(Value::Number(a.list(0)?.len() as f64))
    }),
    ("List.Covariance", 2, 2, |_, a| {
        let (x, y) = (numbers(a.list(0)?)?, numbers(a.list(1)?)?);
        if x.len() != y.len() {
            return Err(Fault::expression(
                "списки разной длины",
                "the lists have different lengths",
            ));
        }
        if x.is_empty() {
            return Ok(Value::Null);
        }
        let count = x.len() as f64;
        let (mx, my) = (x.iter().sum::<f64>() / count, y.iter().sum::<f64>() / count);
        let total: f64 = x.iter().zip(&y).map(|(x, y)| (x - mx) * (y - my)).sum();
        Ok(Value::Number(total / count))
    }),
    ("List.DateTimeZones", 3, 3, series),
    ("List.DateTimes", 3, 3, series),
    ("List.Dates", 3, 3, series),
    ("List.Difference", 2, 3, |e, a| {
        multiset(e, a, |found| !found)
    }),
    ("List.Distinct", 1, 2, |e, a| {
        let equation = Equation::new(a.at(1), e)?;
        let mut index = Index::new(&equation);
        let mut output = Vec::new();
        for item in a.list(0)?.iter() {
            let item = item.clone()?;
            let key = equation.select(e, &item)?;
            if index.insert(e, &key)?.1 {
                output.push(Ok(item));
            }
        }
        Ok(Value::List(output.into()))
    }),
    ("List.Durations", 3, 3, series),
    ("List.FindText", 2, 2, |_, a| {
        let part = a.text(1)?;
        Ok(Value::List(
            a.list(0)?
                .iter()
                .filter(|item| matches!(item, Ok(Value::Text(text)) if text.contains(&**part)))
                .cloned()
                .collect(),
        ))
    }),
    ("List.First", 1, 2, |_, a| {
        a.list(0)?
            .first()
            .cloned()
            .unwrap_or_else(|| Ok(a.at(1).clone()))
    }),
    ("List.FirstN", 2, 2, |e, a| {
        let items = a.list(0)?;
        let end = prefix(e, items.iter(), a.at(1))?;
        Ok(Value::List(items[..end].into()))
    }),
    ("List.Generate", 3, 4, |e, a| {
        let mut state = e.call(a.at(0), &[])?;
        let mut output = Vec::new();
        while logical(&e.call(a.at(1), std::slice::from_ref(&state))?)? {
            e.spend(1)?;
            output.push(if a.has(3) {
                contained(e.call(a.at(3), std::slice::from_ref(&state)))?
            } else {
                Ok(state.clone())
            });
            state = e.call(a.at(2), &[state])?;
        }
        Ok(Value::List(output.into()))
    }),
    ("List.InsertRange", 3, 3, |_, a| {
        spliced(a.list(0)?, a.count(1)?, 0, a.list(2)?)
    }),
    ("List.Intersect", 1, 2, |e, a| {
        let equation = Equation::new(a.at(1), e)?;
        let mut lists = values_of(a.list(0)?)?.into_iter();
        let Some(Value::List(first)) = lists.next() else {
            return Ok(Value::list([]));
        };
        let mut current = values_of(&first)?;
        for list in lists {
            let Value::List(other) = list else {
                return Err(super::wrong_type(&list, "list"));
            };
            current = matched(e, &equation, &current, &values_of(&other)?, |found| found)?;
        }
        Ok(Value::list(current))
    }),
    ("List.IsDistinct", 1, 2, |e, a| {
        let equation = Equation::new(a.at(1), e)?;
        let mut index = Index::new(&equation);
        for item in a.list(0)?.iter() {
            let key = equation.select(e, &item.clone()?)?;
            if !index.insert(e, &key)?.1 {
                return Ok(Value::Logical(false));
            }
        }
        Ok(Value::Logical(true))
    }),
    ("List.IsEmpty", 1, 1, |_, a| {
        Ok(Value::Logical(a.list(0)?.is_empty()))
    }),
    ("List.Last", 1, 2, |_, a| {
        a.list(0)?
            .last()
            .cloned()
            .unwrap_or_else(|| Ok(a.at(1).clone()))
    }),
    ("List.LastN", 2, 2, |e, a| {
        let items = a.list(0)?;
        let count = prefix(e, items.iter().rev(), a.at(1))?;
        Ok(Value::List(items[items.len() - count..].into()))
    }),
    ("List.MatchesAll", 2, 2, |e, a| {
        for item in a.list(0)?.iter() {
            if !logical(&e.call(a.at(1), &[item.clone()?])?)? {
                return Ok(Value::Logical(false));
            }
        }
        Ok(Value::Logical(true))
    }),
    ("List.MatchesAny", 2, 2, |e, a| {
        for item in a.list(0)?.iter() {
            if logical(&e.call(a.at(1), &[item.clone()?])?)? {
                return Ok(Value::Logical(true));
            }
        }
        Ok(Value::Logical(false))
    }),
    ("List.Max", 1, 4, |e, a| {
        Ok(extremes(e, a.list(0)?, a.at(2), true)?
            .first()
            .cloned()
            .unwrap_or_else(|| a.at(1).clone()))
    }),
    ("List.MaxN", 2, 4, |e, a| {
        let found = extremes(e, a.list(0)?, a.at(2), true)?;
        limited(e, found, a.at(1))
    }),
    ("List.Median", 1, 2, |e, a| {
        let items = extremes(e, a.list(0)?, a.at(1), false)?;
        if items.is_empty() {
            return Ok(Value::Null);
        }
        let middle = items.len() / 2;
        if items.len() % 2 == 1 {
            return Ok(items[middle].clone());
        }
        match (&items[middle - 1], &items[middle]) {
            (Value::Number(a), Value::Number(b)) => Ok(Value::Number(f64::midpoint(*a, *b))),
            (first, _) => Ok(first.clone()),
        }
    }),
    ("List.Min", 1, 4, |e, a| {
        Ok(extremes(e, a.list(0)?, a.at(2), false)?
            .first()
            .cloned()
            .unwrap_or_else(|| a.at(1).clone()))
    }),
    ("List.MinN", 2, 4, |e, a| {
        let found = extremes(e, a.list(0)?, a.at(2), false)?;
        limited(e, found, a.at(1))
    }),
    ("List.Mode", 1, 2, |e, a| {
        Ok(modes(e, a)?.last().cloned().unwrap_or_default())
    }),
    ("List.Modes", 1, 2, |e, a| Ok(Value::list(modes(e, a)?))),
    ("List.NonNullCount", 1, 1, |_, a| {
        Ok(Value::Number(present(a.list(0)?)?.len() as f64))
    }),
    ("List.Numbers", 2, 3, |e, a| {
        let (start, count) = (a.number(0)?, a.count(1)?);
        let step = a.number_or(2, 1.0)?;
        e.spend(count)?;
        Ok(Value::list(
            (0..count).map(|at| Value::Number(start + step * at as f64)),
        ))
    }),
    ("List.Percentile", 2, 3, percentile),
    ("List.PositionOf", 2, 4, |e, a| {
        positions(e, a, std::slice::from_ref(a.at(1)))
    }),
    ("List.PositionOfAny", 2, 4, |e, a| {
        let wanted = values_of(a.list(1)?)?;
        positions(e, a, &wanted)
    }),
    ("List.Positions", 1, 1, |_, a| {
        Ok(Value::list(
            (0..a.list(0)?.len()).map(|at| Value::Number(at as f64)),
        ))
    }),
    ("List.Product", 1, 2, |_, a| {
        let items = numbers(a.list(0)?)?;
        if items.is_empty() {
            return Ok(Value::Null);
        }
        Ok(Value::Number(items.iter().product()))
    }),
    ("List.Random", 1, 2, |e, a| {
        let count = a.count(0)?;
        e.spend(count)?;
        Ok(Value::list(
            (0..count)
                .map(|_| Value::Number(e.host.random()))
                .collect::<Vec<_>>(),
        ))
    }),
    ("List.Range", 2, 3, |_, a| {
        let items = a.list(0)?;
        let start = a.count(1)?.min(items.len());
        let count = a.count_or(2, ANY)?.min(items.len() - start);
        Ok(Value::List(items[start..start + count].into()))
    }),
    ("List.RemoveFirstN", 1, 2, skip_first),
    ("List.RemoveItems", 2, 2, |e, a| {
        let equation = Equation::new(&Value::Null, e)?;
        filtered(e, a.list(0)?, a.list(1)?, &equation)
    }),
    ("List.RemoveLastN", 1, 2, |e, a| {
        let items = a.list(0)?;
        let one = Value::Number(1.0);
        let rule = if a.has(1) { a.at(1) } else { &one };
        let count = prefix(e, items.iter().rev(), rule)?;
        Ok(Value::List(items[..items.len() - count].into()))
    }),
    ("List.RemoveMatchingItems", 2, 3, |e, a| {
        let equation = Equation::new(a.at(2), e)?;
        filtered(e, a.list(0)?, a.list(1)?, &equation)
    }),
    ("List.RemoveNulls", 1, 1, |_, a| {
        Ok(Value::List(
            a.list(0)?
                .iter()
                .filter(|item| !matches!(item, Ok(Value::Null)))
                .cloned()
                .collect(),
        ))
    }),
    ("List.RemoveRange", 2, 3, |_, a| {
        spliced(a.list(0)?, a.count(1)?, a.count_or(2, 1)?, &[])
    }),
    ("List.Repeat", 2, 2, |e, a| {
        let (items, count) = (a.list(0)?, a.count(1)?);
        e.spend(items.len().saturating_mul(count))?;
        Ok(Value::List(
            std::iter::repeat_n(items, count)
                .flat_map(|items| items.iter().cloned())
                .collect(),
        ))
    }),
    ("List.ReplaceMatchingItems", 2, 3, |e, a| {
        let equation = Equation::new(a.at(2), e)?;
        let pairs = super::pairs_of(a.at(1))?;
        let mut output = Vec::new();
        for item in a.list(0)?.iter() {
            let item = item.clone()?;
            let key = equation.select(e, &item)?;
            let mut value = item;
            for pair in &pairs {
                let old = equation.select(e, pair.at(0))?;
                if equation.same(e, &key, &old)? {
                    value = pair.at(1).clone();
                    break;
                }
            }
            output.push(Ok(value));
        }
        Ok(Value::List(output.into()))
    }),
    ("List.ReplaceRange", 4, 4, |_, a| {
        spliced(a.list(0)?, a.count(1)?, a.count(2)?, a.list(3)?)
    }),
    ("List.ReplaceValue", 4, 4, |e, a| {
        let mut output = Vec::new();
        for item in a.list(0)?.iter() {
            output.push(contained(
                e.call(a.at(3), &[item.clone()?, a.at(1).clone(), a.at(2).clone()]),
            )?);
        }
        Ok(Value::List(output.into()))
    }),
    ("List.Reverse", 1, 1, |_, a| {
        Ok(Value::List(a.list(0)?.iter().rev().cloned().collect()))
    }),
    ("List.Select", 2, 2, |e, a| {
        let mut output = Vec::new();
        for item in a.list(0)?.iter() {
            let value = item.clone()?;
            if logical(&e.call(a.at(1), std::slice::from_ref(&value))?)? {
                output.push(Ok(value));
            }
        }
        Ok(Value::List(output.into()))
    }),
    ("List.Single", 1, 1, |_, a| single(a, true)),
    ("List.SingleOrDefault", 1, 2, |_, a| single(a, false)),
    ("List.Skip", 1, 2, skip_first),
    ("List.Sort", 1, 2, |e, a| {
        let items = values_of(a.list(0)?)?;
        let keys = keys(a.at(1))?;
        let sorted = sort(e, &items, &keys, |eval, item, key| match &key.selector {
            Some(selector) => eval.call(selector, std::slice::from_ref(item)),
            None => Ok(item.clone()),
        })?;
        Ok(Value::list(sorted))
    }),
    ("List.Split", 2, 2, |_, a| {
        let size = a.count(1)?.max(1);
        Ok(Value::list(
            a.list(0)?
                .chunks(size)
                .map(|chunk| Value::List(chunk.into())),
        ))
    }),
    ("List.StandardDeviation", 1, 2, |_, a| deviation(a.list(0)?)),
    ("List.Sum", 1, 2, |_, a| sum(a.list(0)?)),
    ("List.Times", 3, 3, series),
    ("List.Transform", 2, 2, |e, a| {
        let items = a.list(0)?;
        e.spend(items.len())?;
        let mut output = Vec::with_capacity(items.len());
        for item in items.iter() {
            output.push(match item {
                Ok(item) => contained(e.call(a.at(1), std::slice::from_ref(item)))?,
                Err(fault) => Err(fault.clone()),
            });
        }
        Ok(Value::List(output.into()))
    }),
    ("List.TransformMany", 3, 3, |e, a| {
        let mut output = Vec::new();
        for item in a.list(0)?.iter() {
            let item = item.clone()?;
            let inner = e.call(a.at(1), std::slice::from_ref(&item))?;
            let Value::List(inner) = inner else {
                return Err(super::wrong_type(&inner, "list"));
            };
            for other in inner.iter() {
                e.spend(1)?;
                output.push(contained(e.call(a.at(2), &[item.clone(), other.clone()?]))?);
            }
        }
        Ok(Value::List(output.into()))
    }),
    ("List.Union", 1, 2, |e, a| {
        let equation = Equation::new(a.at(1), e)?;
        let mut output: Vec<Value> = Vec::new();
        for list in values_of(a.list(0)?)? {
            let Value::List(list) = list else {
                return Err(super::wrong_type(&list, "list"));
            };
            // Повторы считаются: объединение берёт наибольшее их число.
            let extra = matched(e, &equation, &values_of(&list)?, &output, |found| !found)?;
            output.extend(extra);
        }
        Ok(Value::list(output))
    }),
    ("List.Zip", 1, 1, |e, a| {
        let mut lists = Vec::new();
        for list in values_of(a.list(0)?)? {
            match list {
                Value::List(items) => lists.push(items),
                other => return Err(super::wrong_type(&other, "list")),
            }
        }
        let length = lists.iter().map(|own| own.len()).max().unwrap_or(0);
        e.spend(length * lists.len())?;
        Ok(Value::list((0..length).map(|at| {
            Value::List(
                lists
                    .iter()
                    .map(|own| own.get(at).cloned().unwrap_or(Ok(Value::Null)))
                    .collect(),
            )
        })))
    }),
];

/// Значения без `null`.
pub(super) fn present(items: &[Cell]) -> Result<Vec<Value>, Fault> {
    items
        .iter()
        .filter(|item| !matches!(item, Ok(Value::Null)))
        .cloned()
        .collect()
}

pub(super) fn numbers(items: &[Cell]) -> Result<Vec<f64>, Fault> {
    present(items)?
        .iter()
        .map(|item| match item {
            Value::Number(number) => Ok(*number),
            other => Err(super::wrong_type(other, "number")),
        })
        .collect()
}

/// Сумма чисел или промежутков. Длинные суммы копеек не накапливают ошибку.
pub(super) fn sum(items: &[Cell]) -> Cell {
    let items = present(items)?;
    let Some(first) = items.first() else {
        return Ok(Value::Null);
    };
    if matches!(first, Value::Number(_)) {
        let (mut total, mut correction) = (0.0f64, 0.0f64);
        for item in &items {
            let Value::Number(number) = item else {
                return Err(super::wrong_type(item, "number"));
            };
            let next = total + number;
            correction += if total.abs() >= number.abs() {
                (total - next) + number
            } else {
                (number - next) + total
            };
            total = next;
        }
        let exact = total + correction;
        return Ok(Value::Number(if exact.is_finite() { exact } else { total }));
    }
    let mut total = first.clone();
    for item in &items[1..] {
        total = arithmetic(Binary::Add, &total, item)?;
    }
    Ok(total)
}

pub(super) fn average(items: &[Cell]) -> Cell {
    let values = present(items)?;
    let Some(first) = values.first() else {
        return Ok(Value::Null);
    };
    let count = Value::Number(values.len() as f64);
    if matches!(first, Value::Number(_) | Value::Duration(_)) {
        return arithmetic(Binary::Divide, &sum(items)?, &count);
    }
    // Средняя дата считается через средний сдвиг от первой.
    let mut shifts = Vec::with_capacity(values.len());
    for value in &values {
        shifts.push(Ok(arithmetic(Binary::Subtract, value, first)?));
    }
    let shift = arithmetic(Binary::Divide, &sum(&shifts)?, &count)?;
    arithmetic(Binary::Add, first, &shift)
}

pub(super) fn deviation(items: &[Cell]) -> Cell {
    let items = numbers(items)?;
    if items.len() < 2 {
        return Ok(Value::Null);
    }
    let count = items.len() as f64;
    let mean = items.iter().sum::<f64>() / count;
    let total: f64 = items.iter().map(|own| (own - mean).powi(2)).sum();
    Ok(Value::Number((total / (count - 1.0)).sqrt()))
}

/// Сколько первых элементов подходит под число или условие.
pub(super) fn prefix<'i>(
    eval: &mut Eval<'_>,
    items: impl ExactSizeIterator<Item = &'i Cell>,
    rule: &Value,
) -> Result<usize, Fault> {
    let length = items.len();
    match rule {
        Value::Null => Ok(1.min(length)),
        Value::Number(_) => Ok(std::slice::from_ref(rule).count(0)?.min(length)),
        Value::Function(_) => {
            for (at, item) in items.enumerate() {
                if !logical(&eval.call(rule, &[item.clone()?])?)? {
                    return Ok(at);
                }
            }
            Ok(length)
        }
        other => Err(super::wrong_type(other, "number")),
    }
}

fn skip_first(eval: &mut Eval<'_>, a: &[Value]) -> Cell {
    let items = a.list(0)?;
    let start = prefix(eval, items.iter(), a.at(1))?;
    Ok(Value::List(items[start..].into()))
}

fn contains(eval: &mut Eval<'_>, a: &[Value], wanted: &[Value], all: bool) -> Cell {
    let equation = Equation::new(a.at(2), eval)?;
    let mut index = Index::new(&equation);
    for item in a.list(0)?.iter() {
        let key = equation.select(eval, &item.clone()?)?;
        index.insert(eval, &key)?;
    }
    for value in wanted {
        let key = equation.select(eval, value)?;
        if index.find(eval, &key)?.is_some() != all {
            return Ok(Value::Logical(!all));
        }
    }
    Ok(Value::Logical(all))
}

/// Сопоставляет элементы с учётом повторов и оставляет нужные.
fn matched(
    eval: &mut Eval<'_>,
    equation: &Equation,
    items: &[Value],
    others: &[Value],
    keep: impl Fn(bool) -> bool,
) -> Result<Vec<Value>, Fault> {
    let mut index = Index::new(equation);
    let mut left: Vec<usize> = Vec::new();
    for other in others {
        let key = equation.select(eval, other)?;
        let (at, is_new) = index.insert(eval, &key)?;
        if is_new {
            left.push(0);
        }
        left[at] += 1;
    }
    let mut output = Vec::new();
    for item in items {
        let key = equation.select(eval, item)?;
        let found = match index.find(eval, &key)? {
            Some(at) if left[at] > 0 => {
                left[at] -= 1;
                true
            }
            _ => false,
        };
        if keep(found) {
            output.push(item.clone());
        }
    }
    Ok(output)
}

fn multiset(eval: &mut Eval<'_>, a: &[Value], keep: impl Fn(bool) -> bool) -> Cell {
    let equation = Equation::new(a.at(2), eval)?;
    let (items, others) = (values_of(a.list(0)?)?, values_of(a.list(1)?)?);
    Ok(Value::list(matched(
        eval, &equation, &items, &others, keep,
    )?))
}

/// Убирает все вхождения перечисленных значений.
fn filtered(eval: &mut Eval<'_>, items: &[Cell], removed: &[Cell], equation: &Equation) -> Cell {
    let mut index = Index::new(equation);
    for item in removed {
        let key = equation.select(eval, &item.clone()?)?;
        index.insert(eval, &key)?;
    }
    let mut output = Vec::new();
    for item in items {
        let value = item.clone()?;
        let key = equation.select(eval, &value)?;
        if index.find(eval, &key)?.is_none() {
            output.push(Ok(value));
        }
    }
    Ok(Value::List(output.into()))
}

/// Отсортированные значения без `null`, начиная с крайнего.
fn extremes(
    eval: &mut Eval<'_>,
    items: &[Cell],
    criteria: &Value,
    largest: bool,
) -> Result<Vec<Value>, Fault> {
    let items = present(items)?;
    let mut keys = keys(criteria)?;
    // Наименьшее и наибольшее ищут только среди значений одного типа.
    if keys
        .iter()
        .all(|key| key.selector.is_none() && key.comparer.is_none())
    {
        for pair in items.windows(2) {
            pair[0].compare(&pair[1])?;
        }
    }
    if largest {
        for key in &mut keys {
            key.is_descending = !key.is_descending;
        }
    }
    sort(eval, &items, &keys, |eval, item, key| match &key.selector {
        Some(selector) => eval.call(selector, std::slice::from_ref(item)),
        None => Ok(item.clone()),
    })
}

fn limited(eval: &mut Eval<'_>, items: Vec<Value>, rule: &Value) -> Cell {
    let cells: Arc<[Cell]> = items.into_iter().map(Ok).collect();
    let end = prefix(eval, cells.iter(), rule)?;
    Ok(Value::List(cells[..end].into()))
}

fn modes(eval: &mut Eval<'_>, a: &[Value]) -> Result<Vec<Value>, Fault> {
    let equation = Equation::new(a.at(1), eval)?;
    let mut index = Index::new(&equation);
    let mut counts: Vec<(usize, Value)> = Vec::new();
    for item in present(a.list(0)?)? {
        let key = equation.select(eval, &item)?;
        let (at, is_new) = index.insert(eval, &key)?;
        if is_new {
            counts.push((0, item));
        }
        counts[at].0 += 1;
    }
    let most = counts.iter().map(|(count, _)| *count).max().unwrap_or(0);
    Ok(counts
        .into_iter()
        .filter(|(count, _)| *count == most)
        .map(|(_, value)| value)
        .collect())
}

fn positions(eval: &mut Eval<'_>, a: &[Value], wanted: &[Value]) -> Cell {
    let equation = Equation::new(a.at(3), eval)?;
    let mut keys = Vec::new();
    for value in wanted {
        keys.push(equation.select(eval, value)?);
    }
    let mut found = Vec::new();
    for (at, item) in a.list(0)?.iter().enumerate() {
        let key = equation.select(eval, &item.clone()?)?;
        for wanted in &keys {
            if equation.same(eval, &key, wanted)? {
                found.push(at);
                break;
            }
        }
    }
    let one = |at: Option<&usize>| Value::Number(at.map_or(-1.0, |at| *at as f64));
    Ok(match a.number_or(2, 0.0)? as i32 {
        0 => one(found.first()),
        1 => one(found.last()),
        _ => Value::list(found.iter().map(|at| Value::Number(*at as f64))),
    })
}

fn single(a: &[Value], is_strict: bool) -> Cell {
    let items = a.list(0)?;
    match items.len() {
        1 => items[0].clone(),
        0 if !is_strict => Ok(a.at(1).clone()),
        _ => Err(Fault::expression(
            format!("в списке элементов: {}, нужен один", items.len()),
            format!("the list has {} elements, expected one", items.len()),
        )),
    }
}

fn spliced(items: &[Cell], at: usize, count: usize, part: &[Cell]) -> Cell {
    let end = at.checked_add(count).filter(|end| *end <= items.len());
    let end = end.ok_or_else(|| {
        Fault::expression(
            "диапазон выходит за пределы списка",
            "the range is outside the list",
        )
    })?;
    Ok(Value::List(
        items[..at]
            .iter()
            .chain(part)
            .chain(&items[end..])
            .cloned()
            .collect(),
    ))
}

/// Арифметическая последовательность дат, времени или промежутков.
fn series(eval: &mut Eval<'_>, a: &[Value]) -> Cell {
    let (first, count, step) = (a.at(0), a.count(1)?, a.at(2));
    let Value::Duration(step) = step else {
        return Err(super::wrong_type(step, "duration"));
    };
    eval.spend(count)?;
    let mut output = Vec::with_capacity(count);
    for at in 0..count as i64 {
        let shift = Value::Duration(step.saturating_mul(at));
        output.push(match first {
            // Доли суток накапливаются и только потом отбрасываются.
            Value::Date(day) => {
                let start = Value::DateTime(i64::from(*day) * TICKS_PER_DAY);
                match arithmetic(Binary::Add, &start, &shift)? {
                    Value::DateTime(ticks) => Value::Date(split_moment(ticks).0),
                    other => other,
                }
            }
            _ => arithmetic(Binary::Add, first, &shift)?,
        });
    }
    Ok(Value::list(output))
}

fn percentile(_: &mut Eval<'_>, a: &[Value]) -> Cell {
    let mut items = numbers(a.list(0)?)?;
    items.sort_by(f64::total_cmp);
    let mode = match a.at(2) {
        options @ Value::Record(_) => match super::option(options, "PercentileMode")? {
            Some(Value::Number(mode)) => *mode as i32,
            _ => 1,
        },
        _ => 1,
    };
    let count = items.len() as f64;
    let one = |part: f64| -> Cell {
        if items.is_empty() || !(0.0..=1.0).contains(&part) {
            return Ok(Value::Null);
        }
        if mode == 4 {
            let at = ((part * count).ceil() as usize).max(1) - 1;
            return Ok(Value::Number(items[at]));
        }
        let place = if mode == 2 {
            part * (count + 1.0) - 1.0
        } else {
            part * (count - 1.0)
        };
        if place < 0.0 || place > count - 1.0 {
            return Err(Fault::expression(
                "доля выходит за пределы списка",
                "the percentile is outside the list",
            ));
        }
        let low = place.floor();
        let (a, b) = (items[low as usize], items[place.ceil() as usize]);
        Ok(Value::Number(a + (b - a) * (place - low)))
    };
    match a.at(1) {
        Value::List(parts) => {
            let parts = numbers(parts)?;
            let found: Result<Vec<_>, _> = parts.into_iter().map(one).collect();
            Ok(Value::list(found?))
        }
        _ => one(a.number(1)?),
    }
}
