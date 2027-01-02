//! Порядок сортировки и правила равенства, которые в M задаются функциями,
//! парами и списками.

use std::cmp::Ordering;
use std::collections::HashMap;

use super::{arity, values_of};
use crate::eval::Eval;
use crate::fault::Fault;
use crate::value::{Cell, Function, Value};

/// Одно правило сортировки.
pub(super) struct Key {
    pub selector: Option<Value>,
    pub is_descending: bool,
    pub comparer: Option<Value>,
}

fn is_order(value: &Value) -> bool {
    matches!(value, Value::Number(_))
}

/// Функция из двух аргументов сравнивает, из одного — выбирает ключ.
fn single(value: &Value) -> Result<Key, Fault> {
    let mut key = Key {
        selector: None,
        is_descending: false,
        comparer: None,
    };
    match value {
        Value::Null => {}
        Value::Number(order) => key.is_descending = *order == 1.0,
        Value::Function(_) if arity(value) == 2 => key.comparer = Some(value.clone()),
        Value::Function(_) | Value::Text(_) => key.selector = Some(value.clone()),
        Value::List(items) => {
            let items = values_of(items)?;
            key.selector = items.first().filter(|own| !own.is_null()).cloned();
            match items.get(1) {
                Some(Value::Number(order)) => key.is_descending = *order == 1.0,
                Some(comparer @ Value::Function(_)) => key.comparer = Some(comparer.clone()),
                _ => {}
            }
        }
        other => return Err(super::wrong_type(other, "function")),
    }
    Ok(key)
}

pub(super) fn keys(value: &Value) -> Result<Vec<Key>, Fault> {
    if let Value::List(items) = value {
        let items = values_of(items)?;
        let is_pair = items.len() == 2
            && !matches!(items[0], Value::List(_))
            && (is_order(&items[1]) || matches!(&items[1], Value::Function(_)))
            && !is_order(&items[0]);
        if !is_pair {
            return items.iter().map(single).collect();
        }
    }
    Ok(vec![single(value)?])
}

/// Сортирует с сохранением порядка равных. `select` достаёт ключ.
pub(super) fn sort<T: Clone>(
    eval: &mut Eval<'_>,
    items: &[T],
    keys: &[Key],
    mut select: impl FnMut(&mut Eval<'_>, &T, &Key) -> Cell,
) -> Result<Vec<T>, Fault> {
    let mut ranked = Vec::with_capacity(items.len());
    for (at, item) in items.iter().enumerate() {
        let mut values = Vec::with_capacity(keys.len());
        for key in keys {
            values.push(select(eval, item, key)?);
        }
        ranked.push((values, at));
    }
    let mut failure = None;
    ranked.sort_by(|(a, x), (b, y)| {
        if failure.is_some() {
            return Ordering::Equal;
        }
        for (at, key) in keys.iter().enumerate() {
            let order = match &key.comparer {
                Some(comparer) => eval
                    .call(comparer, &[a[at].clone(), b[at].clone()])
                    .and_then(|value| sign(&value)),
                None => a[at].compare(&b[at]),
            };
            match order {
                Ok(Ordering::Equal) => {}
                Ok(order) if key.is_descending => return order.reverse(),
                Ok(order) => return order,
                Err(fault) => {
                    failure = Some(fault);
                    return Ordering::Equal;
                }
            }
        }
        x.cmp(y)
    });
    match failure {
        Some(fault) => Err(fault),
        None => Ok(ranked
            .into_iter()
            .map(|(_, at)| items[at].clone())
            .collect()),
    }
}

/// Ответ сравнивающей функции: число или логическое «равно».
pub(super) fn sign(value: &Value) -> Result<Ordering, Fault> {
    match value {
        Value::Number(number) => Ok(number.partial_cmp(&0.0).unwrap_or(Ordering::Equal)),
        Value::Logical(true) => Ok(Ordering::Equal),
        Value::Logical(false) => Ok(Ordering::Greater),
        other => Err(super::wrong_type(other, "number")),
    }
}

/// Сравнение без учёта регистра распознаётся, чтобы искать по ключу.
pub(super) fn ignores_case(comparer: &Value, eval: &mut Eval<'_>) -> Result<bool, Fault> {
    if !matches!(comparer, Value::Function(_)) {
        return Ok(false);
    }
    if let Value::Function(Function::Native(native)) = comparer {
        return Ok(native.name == "Comparer.OrdinalIgnoreCase");
    }
    let answer = eval.call(comparer, &[Value::text("a"), Value::text("A")])?;
    Ok(sign(&answer)? == Ordering::Equal)
}

/// Правило равенства: ключ и, возможно, своя функция сравнения.
pub(super) struct Equation {
    selector: Option<Value>,
    comparer: Comparer,
}

enum Comparer {
    Exact,
    IgnoreCase,
    Custom(Value),
}

impl Equation {
    pub fn new(value: &Value, eval: &mut Eval<'_>) -> Result<Self, Fault> {
        let key = single(value)?;
        let comparer = match key.comparer {
            None => Comparer::Exact,
            Some(own) => match &own {
                Value::Function(Function::Native(native))
                    if matches!(native.name, "Comparer.Ordinal" | "Value.Equals") =>
                {
                    Comparer::Exact
                }
                _ if ignores_case(&own, eval)? => Comparer::IgnoreCase,
                _ => Comparer::Custom(own),
            },
        };
        Ok(Self {
            selector: key.selector,
            comparer,
        })
    }

    pub fn select(&self, eval: &mut Eval<'_>, value: &Value) -> Cell {
        match &self.selector {
            Some(selector) => eval.call(selector, std::slice::from_ref(value)),
            None => Ok(value.clone()),
        }
    }

    pub fn same(&self, eval: &mut Eval<'_>, a: &Value, b: &Value) -> Result<bool, Fault> {
        match &self.comparer {
            Comparer::Exact => a.equals(b),
            Comparer::IgnoreCase => folded(a).equals(&folded(b)),
            Comparer::Custom(comparer) => {
                let answer = eval.call(comparer, &[a.clone(), b.clone()])?;
                Ok(sign(&answer)? == Ordering::Equal)
            }
        }
    }
}

fn folded(value: &Value) -> Value {
    match value {
        Value::Text(text) => Value::text(text.to_lowercase()),
        Value::List(items) => Value::List(
            items
                .iter()
                .map(|item| item.as_ref().map(folded).map_err(Clone::clone))
                .collect(),
        ),
        Value::Record(record) => Value::Record(crate::value::Record {
            names: record.names.clone(),
            cells: record
                .cells
                .iter()
                .map(|cell| cell.as_ref().map(folded).map_err(Clone::clone))
                .collect(),
        }),
        other => other.clone(),
    }
}

/// Набор различных значений. Обычное равенство ищет по ключу, своя функция
/// сравнивает со всеми найденными.
pub(super) struct Index<'e> {
    equation: &'e Equation,
    keys: HashMap<Vec<u8>, usize>,
    values: Vec<Value>,
}

impl<'e> Index<'e> {
    pub fn new(equation: &'e Equation) -> Self {
        Self {
            equation,
            keys: HashMap::new(),
            values: Vec::new(),
        }
    }

    fn key(&self, value: &Value) -> Result<Vec<u8>, Fault> {
        let mut key = Vec::new();
        if matches!(self.equation.comparer, Comparer::IgnoreCase) {
            folded(value).write_key(&mut key)?;
        } else {
            value.write_key(&mut key)?;
        }
        Ok(key)
    }

    pub fn find(&self, eval: &mut Eval<'_>, value: &Value) -> Result<Option<usize>, Fault> {
        if matches!(self.equation.comparer, Comparer::Custom(_)) {
            for (at, own) in self.values.iter().enumerate() {
                if self.equation.same(eval, own, value)? {
                    return Ok(Some(at));
                }
            }
            return Ok(None);
        }
        Ok(self.keys.get(&self.key(value)?).copied())
    }

    /// Номер значения и признак, что оно встретилось впервые.
    pub fn insert(&mut self, eval: &mut Eval<'_>, value: &Value) -> Result<(usize, bool), Fault> {
        if let Some(at) = self.find(eval, value)? {
            return Ok((at, false));
        }
        let at = self.values.len();
        if matches!(self.equation.comparer, Comparer::Custom(_)) {
            self.values.push(value.clone());
        } else {
            self.values.push(Value::Null);
            let key = self.key(value)?;
            self.keys.insert(key, at);
        }
        Ok((at, true))
    }
}
