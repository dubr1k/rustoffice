//! Наборы MDX: перечисления, дети столбца, отбор, порядок и лучшие члены.

use std::cmp::Ordering;

use crate::dataset::Dataset;
use crate::definition::same;
use crate::eval::Eval;
use crate::fault::Fault;
use crate::scalar::Scalar;

use super::parse::{Sign, Term};
use super::{Coordinate, MAX_MEMBERS, Tuple, joined, mixed};

pub(super) fn too_many() -> Fault {
    Fault::stop(
        "в наборе слишком много членов",
        "the set has too many members",
    )
}

fn not_a_set() -> Fault {
    Fault::new(
        "вместо набора записано другое выражение",
        "the expression is not a set",
    )
}

fn not_a_number() -> Fault {
    Fault::new(
        "в наборе нужна мера или число",
        "the set function needs a measure or a number",
    )
}

/// В наборе все сочетания должны быть из одних и тех же столбцов.
pub(super) fn check(tuples: &[Tuple]) -> Result<(), Fault> {
    let Some(first) = tuples.first() else {
        return Ok(());
    };
    let is_same = |own: &Tuple| {
        own.len() == first.len()
            && own
                .iter()
                .zip(first)
                .all(|(a, b)| a.hierarchy() == b.hierarchy())
    };
    if tuples.iter().all(is_same) {
        Ok(())
    } else {
        Err(mixed())
    }
}

/// Порядок сочетаний по значениям слева направо. `All` идёт первым.
pub(super) fn natural(data: &Dataset, a: &Tuple, b: &Tuple) -> Ordering {
    let order = |a: &Coordinate, b: &Coordinate| match (a, b) {
        (Coordinate::Value(place, a), Coordinate::Value(other, b)) if place == other => {
            data.column(*place).compare(a, b)
        }
        (Coordinate::Value(_, a), Coordinate::Value(_, b)) => a.rank(b),
        (Coordinate::All(_), Coordinate::Value(..)) => Ordering::Less,
        (Coordinate::Value(..), Coordinate::All(_)) => Ordering::Greater,
        _ => Ordering::Equal,
    };
    let mut orders = a.iter().zip(b).map(|(a, b)| order(a, b));
    orders.find(|own| own.is_ne()).unwrap_or(Ordering::Equal)
}

/// Какую часть упорядоченного набора оставить.
enum Portion {
    Count(usize),
    Sum(f64),
    Percent(f64),
}

impl Dataset {
    pub(super) fn set(&self, eval: &mut Eval<'_>, term: &Term) -> Result<Vec<Tuple>, Fault> {
        match term {
            Term::Path(parts) => {
                let Some((last, head)) = parts.split_last() else {
                    return Err(not_a_set());
                };
                let word = last.text.to_lowercase();
                let is_list = last.is_bare && !head.is_empty();
                let singles = |own: Vec<Coordinate>| own.into_iter().map(|one| vec![one]).collect();
                match word.as_str() {
                    "children" | "members" | "allmembers" if is_list => {
                        if same(&head[0].text, "Measures") && head.len() == 1 {
                            // Цели и статусы показателей в общий список не входят.
                            let count = self.measures.len() - self.kpis.len() * 2;
                            return Ok((0..count)
                                .map(|at| vec![Coordinate::Measure(at)])
                                .collect());
                        }
                        // Последняя часть может повторять имя столбца: `[Т].[С].[С].Members`.
                        let (place, rest) = self.hierarchy(head).ok_or_else(not_a_set)?;
                        let has_level = matches!(
                            rest,
                            [own] if !own.is_key && same(&own.text, &self.column(place).name)
                        );
                        if !rest.is_empty() && !has_level {
                            // У значения столбца детей нет.
                            self.coordinate(head)?;
                            return Ok(Vec::new());
                        }
                        let mut output = self.values_of(place);
                        if word != "children" && !has_level {
                            output.insert(0, Coordinate::All(place));
                        }
                        if output.len() > MAX_MEMBERS {
                            return Err(too_many());
                        }
                        Ok(singles(output))
                    }
                    _ => Ok(vec![self.tuple(term)?]),
                }
            }
            Term::Set(terms) => {
                let mut output = Vec::new();
                for own in terms {
                    output.extend(self.set(eval, own)?);
                    if output.len() > MAX_MEMBERS {
                        return Err(too_many());
                    }
                }
                check(&output)?;
                Ok(output)
            }
            Term::Tuple(terms) => match terms.as_slice() {
                [one] => self.set(eval, one),
                _ => Ok(vec![self.tuple(term)?]),
            },
            Term::Pair(Sign::Multiply, left, right) => {
                let (left, right) = (self.set(eval, left)?, self.set(eval, right)?);
                self.crossed(eval, &left, &right)
            }
            Term::Pair(Sign::Between, left, right) => self.between(left, right),
            Term::Pair(Sign::Add, left, right) => {
                let (left, right) = (self.set(eval, left)?, self.set(eval, right)?);
                distinct(left.into_iter().chain(right).collect())
            }
            Term::Pair(Sign::Subtract, left, right) => {
                let (left, right) = (self.set(eval, left)?, self.set(eval, right)?);
                Ok(without(left, &right))
            }
            Term::Call(name, terms) => self.function(eval, name, terms),
            _ => Err(not_a_set()),
        }
    }

    fn crossed(
        &self,
        eval: &mut Eval<'_>,
        left: &[Tuple],
        right: &[Tuple],
    ) -> Result<Vec<Tuple>, Fault> {
        let count = left.len().saturating_mul(right.len());
        if count > MAX_MEMBERS {
            return Err(too_many());
        }
        eval.spend(count)?;
        let mut output = Vec::with_capacity(count);
        for own in left {
            for other in right {
                output.push(joined(own, other)?);
            }
        }
        Ok(output)
    }

    fn between(&self, left: &Term, right: &Term) -> Result<Vec<Tuple>, Fault> {
        let (left, right) = (self.tuple(left)?, self.tuple(right)?);
        let ([Coordinate::Value(a, from)], [Coordinate::Value(b, to)]) =
            (left.as_slice(), right.as_slice())
        else {
            return Err(mixed());
        };
        if a != b {
            return Err(mixed());
        }
        let (from, to) = match from.rank(to) {
            Ordering::Greater => (to, from),
            _ => (from, to),
        };
        let values = self.values_of(*a).into_iter();
        Ok(values
            .filter(|own| match own {
                Coordinate::Value(_, value) => {
                    value.rank(from) != Ordering::Less && value.rank(to) != Ordering::Greater
                }
                _ => false,
            })
            .map(|own| vec![own])
            .collect())
    }

    fn function(
        &self,
        eval: &mut Eval<'_>,
        name: &str,
        terms: &[Term],
    ) -> Result<Vec<Tuple>, Fault> {
        let first = terms.first().ok_or_else(not_a_set)?;
        let set = self.set(eval, first)?;
        check(&set)?;
        let second = terms.get(1);
        let needed = || second.ok_or_else(not_a_number);
        let count = |eval: &mut Eval<'_>, missing: Option<usize>| match (second, missing) {
            (None, Some(missing)) => Ok(missing),
            (None, None) => Err(not_a_number()),
            (Some(term), _) => {
                let number = self.number(eval, term, &Tuple::new())?;
                Ok(number.max(0.0) as usize)
            }
        };
        match name {
            "head" => {
                let count = count(eval, Some(1))?;
                Ok(set.into_iter().take(count).collect())
            }
            "tail" => {
                let count = count(eval, Some(1))?;
                let skip = set.len().saturating_sub(count);
                Ok(set.into_iter().skip(skip).collect())
            }
            "topcount" | "bottomcount" => {
                let portion = Portion::Count(count(eval, None)?);
                self.best(eval, set, portion, terms.get(2), name.starts_with("top"))
            }
            "topsum" | "bottomsum" => {
                let limit = self.number(eval, needed()?, &Tuple::new())?;
                let by = Some(terms.get(2).ok_or_else(not_a_number)?);
                self.best(eval, set, Portion::Sum(limit), by, name.starts_with("top"))
            }
            "toppercent" | "bottompercent" => {
                let limit = self.number(eval, needed()?, &Tuple::new())?;
                let by = Some(terms.get(2).ok_or_else(not_a_number)?);
                let portion = Portion::Percent(limit);
                self.best(eval, set, portion, by, name.starts_with("top"))
            }
            "order" => {
                let is_descending = match terms.get(2) {
                    None => false,
                    Some(Term::Path(parts)) if parts.len() == 1 => {
                        match parts[0].text.to_lowercase().as_str() {
                            "asc" | "basc" => false,
                            "desc" | "bdesc" => true,
                            _ => return Err(not_a_number()),
                        }
                    }
                    Some(_) => return Err(not_a_number()),
                };
                let mut set = set;
                self.sort_by_value(eval, &mut set, needed()?, is_descending)?;
                Ok(set)
            }
            "filter" => {
                let condition = needed()?;
                let mut output = Vec::new();
                for own in set {
                    if self.holds(eval, condition, &own)? {
                        output.push(own);
                    }
                }
                Ok(output)
            }
            "nonempty" => {
                let by = match second {
                    Some(term) => self.set(eval, term)?,
                    None => vec![Tuple::new()],
                };
                let mut output = Vec::new();
                for own in set {
                    for other in &by {
                        if !self.at(eval, &joined(&own, other)?)?.is_blank() {
                            output.push(own);
                            break;
                        }
                    }
                }
                Ok(output)
            }
            "distinct" => distinct(set),
            "hierarchize" => Ok(set),
            "crossjoin" | "union" | "except" | "intersect" => {
                let mut output = set;
                for term in &terms[1..] {
                    // `ALL` в конце сохраняет повторы. Здесь их не бывает.
                    if matches!(term, Term::Path(parts)
                        if parts.len() == 1 && parts[0].is_bare && same(&parts[0].text, "all"))
                    {
                        continue;
                    }
                    let other = self.set(eval, term)?;
                    output = match name {
                        "crossjoin" => self.crossed(eval, &output, &other)?,
                        "union" => distinct(output.into_iter().chain(other).collect())?,
                        "except" => without(output, &other),
                        _ => {
                            let gone = without(output.clone(), &other);
                            without(output, &gone)
                        }
                    };
                }
                Ok(output)
            }
            _ => Err(Fault::new(
                format!("функция MDX {name} не поддерживается"),
                format!("the MDX function {name} is not supported"),
            )),
        }
    }

    fn best(
        &self,
        eval: &mut Eval<'_>,
        set: Vec<Tuple>,
        portion: Portion,
        by: Option<&Term>,
        is_top: bool,
    ) -> Result<Vec<Tuple>, Fault> {
        let mut lines = Vec::with_capacity(set.len());
        for own in set {
            let value = match by {
                Some(by) => self.scalar(eval, by, &own)?,
                None => Scalar::Blank,
            };
            lines.push((value, own));
        }
        if by.is_some() {
            lines.sort_by(|(a, _), (b, _)| if is_top { b.rank(a) } else { a.rank(b) });
        }
        let limit = match portion {
            Portion::Count(count) => {
                return Ok(lines.into_iter().take(count).map(|(_, own)| own).collect());
            }
            Portion::Sum(limit) => limit,
            Portion::Percent(percent) => {
                let mut total = 0.0;
                for (value, _) in &lines {
                    total += value.number_or_zero()?;
                }
                total * percent / 100.0
            }
        };
        let (mut output, mut sum) = (Vec::new(), 0.0);
        for (value, own) in lines {
            if sum >= limit {
                break;
            }
            sum += value.number_or_zero()?;
            output.push(own);
        }
        Ok(output)
    }

    pub(super) fn sort_by_value(
        &self,
        eval: &mut Eval<'_>,
        tuples: &mut Vec<Tuple>,
        by: &Term,
        is_descending: bool,
    ) -> Result<(), Fault> {
        let mut lines = Vec::with_capacity(tuples.len());
        for own in tuples.drain(..) {
            lines.push((self.scalar(eval, by, &own)?, own));
        }
        lines.sort_by(
            |(a, _), (b, _)| {
                if is_descending { b.rank(a) } else { a.rank(b) }
            },
        );
        tuples.extend(lines.into_iter().map(|(_, own)| own));
        Ok(())
    }

    fn number(&self, eval: &mut Eval<'_>, term: &Term, at: &Tuple) -> Result<f64, Fault> {
        self.scalar(eval, term, at)?.number_or_zero()
    }

    /// Число или мера для члена набора `at`.
    fn scalar(&self, eval: &mut Eval<'_>, term: &Term, at: &Tuple) -> Result<Scalar, Fault> {
        Ok(match term {
            Term::Number(number) => Scalar::Number(*number),
            Term::Negative(inner) => Scalar::Number(-self.number(eval, inner, at)?),
            Term::Tuple(terms) if terms.len() == 1 => self.scalar(eval, &terms[0], at)?,
            Term::Path(_) | Term::Tuple(_) => {
                let own = self.tuple(term)?;
                // Член условия заменяет член набора из того же столбца.
                let mut all: Tuple = at
                    .iter()
                    .filter(|old| own.iter().all(|new| new.hierarchy() != old.hierarchy()))
                    .cloned()
                    .collect();
                all.extend(own);
                self.at(eval, &all)?
            }
            Term::Pair(sign, left, right) => {
                let a = self.number(eval, left, at)?;
                let b = self.number(eval, right, at)?;
                Scalar::Number(match sign {
                    Sign::Add => a + b,
                    Sign::Subtract => a - b,
                    Sign::Multiply => a * b,
                    Sign::Divide if b != 0.0 => a / b,
                    Sign::Divide => return Ok(Scalar::Blank),
                    _ => return Err(not_a_number()),
                })
            }
            _ => return Err(not_a_number()),
        })
    }

    fn holds(&self, eval: &mut Eval<'_>, term: &Term, at: &Tuple) -> Result<bool, Fault> {
        Ok(match term {
            Term::Pair(Sign::And, a, b) => self.holds(eval, a, at)? && self.holds(eval, b, at)?,
            Term::Pair(Sign::Or, a, b) => self.holds(eval, a, at)? || self.holds(eval, b, at)?,
            Term::Not(inner) => !self.holds(eval, inner, at)?,
            Term::Tuple(terms) if terms.len() == 1 => self.holds(eval, &terms[0], at)?,
            Term::Pair(sign, left, right) => {
                let a = self.number(eval, left, at)?;
                let b = self.number(eval, right, at)?;
                match sign {
                    Sign::Equal => a == b,
                    Sign::Unequal => a != b,
                    Sign::Less => a < b,
                    Sign::LessEqual => a <= b,
                    Sign::Greater => a > b,
                    Sign::GreaterEqual => a >= b,
                    _ => return Err(not_a_number()),
                }
            }
            _ => return Err(not_a_number()),
        })
    }
}

/// Ключ сочетания: повторы ищутся без сравнения всех со всеми.
fn key(tuple: &Tuple) -> Vec<(Option<crate::dataset::Place>, usize, crate::scalar::Key)> {
    tuple
        .iter()
        .map(|own| match own {
            Coordinate::All(place) => (Some(*place), 0, Scalar::Blank.key()),
            Coordinate::Value(place, value) => (Some(*place), 1, value.key()),
            Coordinate::Measure(at) => (None, *at, Scalar::Blank.key()),
        })
        .collect()
}

fn distinct(tuples: Vec<Tuple>) -> Result<Vec<Tuple>, Fault> {
    if tuples.len() > MAX_MEMBERS {
        return Err(too_many());
    }
    check(&tuples)?;
    let mut seen = std::collections::HashSet::new();
    Ok(tuples
        .into_iter()
        .filter(|own| seen.insert(key(own)))
        .collect())
}

fn without(tuples: Vec<Tuple>, other: &[Tuple]) -> Vec<Tuple> {
    let gone: std::collections::HashSet<_> = other.iter().map(key).collect();
    tuples
        .into_iter()
        .filter(|own| !gone.contains(&key(own)))
        .collect()
}
