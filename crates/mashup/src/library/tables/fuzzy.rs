//! Нечёткое соединение: строки сходятся, даже если в тексте опечатка, другой
//! регистр или порядок слов.
//!
//! Microsoft не раскрывает точную формулу сходства. Здесь это доля
//! совпавших знаков, поэтому около порога ответы могут отличаться от Excel.

use std::collections::HashMap;
use std::sync::Arc;

use super::join::{Nested, join_kind, key_places, right};
use super::{appended, as_table, table_value};
use crate::eval::Eval;
use crate::fault::Fault;
use crate::kind::{Base, Kind};
use crate::library::{Arguments, Row, bound, option};
use crate::table::{Names, Row as Line, Table};
use crate::value::{Cell, Value};

pub(in crate::library) const TABLE: &[Row] = &[
    ("Table.AddFuzzyClusterColumn", 3, 4, |e, a| {
        let table = a.table(0)?;
        let at = table.names.require(a.text(1)?)?;
        let rules = Rules::read(a.at(3), 1)?;
        let cells = clustered(e, &rules, table, at)?;
        table_value(appended(table, a.text(2)?, Kind::new(Base::Text), cells)?)
    }),
    ("Table.FuzzyGroup", 3, 4, |e, a| {
        let table = a.table(0)?;
        let rules = Rules::read(a.at(3), 1)?;
        // Каждое значение ключа заменяет образец его группы.
        let mut samples: Vec<HashMap<Arc<str>, Value>> = Vec::new();
        for name in a.names(1)? {
            let at = table.names.require(&name)?;
            let cells = clustered(e, &rules, table, at)?;
            let pairs = table.column(at).zip(cells);
            let known = pairs.filter_map(|(own, sample)| match (own, sample) {
                (Ok(Value::Text(own)), Ok(sample)) => Some((own.clone(), sample)),
                _ => None,
            });
            samples.push(known.collect());
        }
        let keys = Value::list(a.names(1)?.into_iter().map(Value::Text));
        let same = bound(2, 2, move |_, pair| {
            let (own, other) = (pair.record(0)?, pair.record(1)?);
            let cells = own.cells.iter().zip(other.cells.iter());
            for ((own, other), known) in cells.zip(&samples) {
                let sample = |cell: &Cell| -> Cell {
                    let value = cell.clone()?;
                    Ok(match &value {
                        Value::Text(text) => known.get(text).cloned().unwrap_or(value),
                        _ => value,
                    })
                };
                if !sample(own)?.equals(&sample(other)?)? {
                    return Ok(Value::Number(1.0));
                }
            }
            Ok(Value::Number(0.0))
        });
        let group = crate::library::find("Table.Group").unwrap_or_default();
        let kind = Value::Number(1.0);
        e.call(
            &group,
            &[a.at(0).clone(), keys, a.at(2).clone(), kind, same],
        )
    }),
    ("Table.FuzzyJoin", 4, 6, |e, a| {
        const NAME: &str = "\u{0}found";
        let kind = join_kind(a.number_or(4, 0.0)?)?;
        let made = nested(e, a, kind, a.at(5), NAME)?;
        let Value::Table(made) = made else {
            return Ok(made);
        };
        let Some(Kind {
            parts: Some(parts), ..
        }) = made.kinds.last()
        else {
            return table_value(made);
        };
        let width = made.width() - 1;
        let names = made.names.list()[..width].iter().cloned();
        let names = names.chain(parts.iter().map(|(name, _)| name.clone()));
        let kinds = made.kinds[..width].iter().cloned();
        let kinds: Arc<[Kind]> = kinds
            .chain(parts.iter().map(|(_, kind)| kind.clone()))
            .collect();
        let mut rows: Vec<Line> = Vec::new();
        for row in made.rows.iter() {
            let (own, found) = row.split_at(width);
            let found = match &found[0] {
                Ok(Value::Table(found)) => found.rows.clone(),
                _ => Arc::default(),
            };
            e.spend(found.len().max(1) * kinds.len())?;
            let blank = vec![Ok(Value::Null); parts.len()];
            let blank = found.is_empty().then(|| Line::from(blank));
            for other in found.iter().chain(&blank) {
                rows.push(own.iter().chain(other.iter()).cloned().collect());
            }
        }
        table_value(Table::typed(Names::new(names.collect())?, kinds, rows))
    }),
    ("Table.FuzzyNestedJoin", 5, 7, |e, a| {
        let kind = join_kind(a.number_or(5, 1.0)?)?;
        nested(e, a, kind, a.at(6), a.text(4)?)
    }),
];

/// Образец группы для каждой ячейки столбца.
fn clustered(
    e: &mut Eval<'_>,
    rules: &Rules,
    table: &Table,
    at: usize,
) -> Result<Vec<Cell>, Fault> {
    // Образец группы — первое из её значений.
    let mut groups: Vec<(Phrase, Value)> = Vec::new();
    let mut known: HashMap<Arc<str>, usize> = HashMap::new();
    let mut cells = Vec::with_capacity(table.rows.len());
    for row in table.rows.iter() {
        let value = row[at].clone()?;
        let Value::Text(text) = &value else {
            cells.push(Ok(value));
            continue;
        };
        let place = match known.get(text) {
            Some(place) => *place,
            None => {
                e.spend(groups.len() + 1)?;
                let own = rules.phrase(text);
                let best = groups
                    .iter()
                    .enumerate()
                    .map(|(place, (other, _))| (place, own.likeness(other)))
                    .filter(|(_, score)| *score >= rules.threshold)
                    .max_by(|a, b| a.1.total_cmp(&b.1).then(b.0.cmp(&a.0)));
                let place = best.map_or(groups.len(), |(place, _)| place);
                if place == groups.len() {
                    groups.push((own, value.clone()));
                }
                known.insert(text.clone(), place);
                place
            }
        };
        cells.push(Ok(groups[place].1.clone()));
    }
    Ok(cells)
}

/// Соединение, которое кладёт похожие строки вложенной таблицей.
fn nested(e: &mut Eval<'_>, a: &[Value], kind: i32, options: &Value, name: &str) -> Cell {
    let (left, right) = (a.table(0)?, right(e, a.at(2))?);
    let rules = Rules::read(options, usize::MAX)?;
    let (left_places, right_places) = key_places(left, a.at(1), &right, a.at(3))?;
    let others: Result<Vec<_>, _> = right
        .rows
        .iter()
        .map(|row| rules.key(row, &right_places))
        .collect();
    let others = others?;
    let similarity = rules.similarity.clone();
    let right = match &similarity {
        Some(name) => {
            let blank = vec![Ok(Value::Null); right.rows.len()];
            appended(&right, name, Kind::new(Base::Number), blank)?
        }
        None => right,
    };
    let mut nested = Nested::new(left, &right, kind);
    for (number, row) in left.rows.iter().enumerate() {
        e.spend(others.len() + 1)?;
        let own = rules.key(row, &left_places)?;
        let mut found: Vec<(usize, f64)> = Vec::new();
        if let Some(own) = &own {
            for (at, other) in others.iter().enumerate() {
                let Some(other) = other else {
                    continue;
                };
                let score = likeness(own, other);
                if score >= rules.threshold {
                    found.push((at, score));
                }
            }
        }
        found.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        found.truncate(rules.matches);
        let rows = found
            .iter()
            .map(|(at, score)| {
                let mut row = right.rows[*at].to_vec();
                if similarity.is_some()
                    && let Some(last) = row.last_mut()
                {
                    *last = Ok(Value::Number(*score));
                }
                Line::from(row)
            })
            .collect();
        let places: Vec<usize> = found.iter().map(|(at, _)| *at).collect();
        nested.add(number, &places, rows);
    }
    nested.finish(name)
}

/// Настройки сравнения.
struct Rules {
    threshold: f64,
    ignores_case: bool,
    ignores_space: bool,
    matches: usize,
    /// Замены из таблицы преобразований: «СПб» — «Санкт-Петербург».
    replaced: HashMap<String, String>,
    similarity: Option<Arc<str>>,
}

impl Rules {
    fn read(options: &Value, matches: usize) -> Result<Self, Fault> {
        let flag = |name: &str| -> Result<bool, Fault> {
            Ok(!matches!(
                option(options, name)?,
                Some(Value::Logical(false))
            ))
        };
        let threshold = match option(options, "Threshold")? {
            Some(Value::Number(own)) if (0.0..=1.0).contains(own) => *own,
            Some(_) => {
                return Err(Fault::expression(
                    "порог сходства — число от 0 до 1",
                    "the similarity threshold is a number from 0 to 1",
                ));
            }
            None => 0.8,
        };
        let mut output = Self {
            threshold,
            ignores_case: flag("IgnoreCase")?,
            ignores_space: flag("IgnoreSpace")?,
            matches: match option(options, "NumberOfMatches")? {
                Some(Value::Number(own)) if *own >= 1.0 => *own as usize,
                _ => matches,
            },
            replaced: HashMap::new(),
            similarity: match option(options, "SimilarityColumnName")? {
                Some(Value::Text(own)) => Some(own.clone()),
                _ => None,
            },
        };
        if let Some(table) = option(options, "TransformationTable")? {
            let table = as_table(table)?;
            let (from, to) = (table.names.require("From")?, table.names.require("To")?);
            for row in table.rows.iter() {
                if let (Ok(Value::Text(from)), Ok(Value::Text(to))) = (&row[from], &row[to]) {
                    output.replaced.insert(output.plain(from), output.plain(to));
                }
            }
        }
        Ok(output)
    }

    /// Текст для сравнения: один пробел между словами, при желании один регистр.
    fn plain(&self, text: &str) -> String {
        let words: Vec<&str> = text.split_whitespace().collect();
        let text = words.join(" ");
        match self.ignores_case {
            true => text.to_lowercase(),
            false => text,
        }
    }

    fn phrase(&self, text: &str) -> Phrase {
        let plain = self.plain(text);
        let plain = self.replaced.get(&plain).cloned().unwrap_or(plain);
        let words = plain.split(' ').map(|own| own.chars().collect()).collect();
        let whole = plain
            .chars()
            .filter(|own| !self.ignores_space || *own != ' ')
            .collect();
        Phrase { whole, words }
    }

    /// Ключ строки. Пустая ячейка ни с чем не сходится.
    fn key(&self, row: &Line, places: &[usize]) -> Result<Option<Vec<Phrase>>, Fault> {
        let mut output = Vec::with_capacity(places.len());
        for at in places {
            match row[*at].clone()? {
                Value::Text(text) => output.push(self.phrase(&text)),
                Value::Null => return Ok(None),
                _ => {
                    return Err(Fault::expression(
                        "нечёткое соединение сравнивает только текст",
                        "a fuzzy join compares text only",
                    ));
                }
            }
        }
        Ok(Some(output))
    }
}

/// Текст целиком и по словам.
struct Phrase {
    whole: Vec<char>,
    words: Vec<Vec<char>>,
}

impl Phrase {
    /// Сходство от 0 до 1. Порядок слов не важен.
    fn likeness(&self, other: &Self) -> f64 {
        let whole = closeness(&self.whole, &other.whole);
        if whole == 1.0 || self.words.len() < 2 && other.words.len() < 2 {
            return whole;
        }
        whole.max(self.by_words(other))
    }

    /// Каждое слово ищет себе ближайшее свободное. Длинные слова весят больше.
    fn by_words(&self, other: &Self) -> f64 {
        /// Слов больше — это уже текст, а не название.
        const MAX_WORDS: usize = 32;
        if self.words.len().max(other.words.len()) > MAX_WORDS {
            return 0.0;
        }
        let mut pairs = Vec::new();
        for (a, own) in self.words.iter().enumerate() {
            for (b, word) in other.words.iter().enumerate() {
                pairs.push((closeness(own, word), a, b));
            }
        }
        pairs.sort_by(|a, b| b.0.total_cmp(&a.0));
        let (mut used, mut taken) = (
            vec![false; self.words.len()],
            vec![false; other.words.len()],
        );
        let mut shared = 0.0;
        for (score, a, b) in pairs {
            if used[a] || taken[b] {
                continue;
            }
            (used[a], taken[b]) = (true, true);
            shared += score * (self.words[a].len() + other.words[b].len()) as f64;
        }
        let all: usize = self.words.iter().chain(&other.words).map(Vec::len).sum();
        if all == 0 { 1.0 } else { shared / all as f64 }
    }
}

/// Сходство ключей из нескольких столбцов — наименьшее по столбцам.
fn likeness(a: &[Phrase], b: &[Phrase]) -> f64 {
    let scores = a.iter().zip(b).map(|(a, b)| a.likeness(b));
    scores.fold(1.0, f64::min)
}

/// Доля знаков, которые не пришлось менять. Перестановка соседних букв — одна
/// правка.
fn closeness(a: &[char], b: &[char]) -> f64 {
    /// Длинный текст сравнивается только целиком.
    const MAX_LENGTH: usize = 256;
    let size = a.len().max(b.len());
    if a == b || size == 0 {
        return 1.0;
    }
    if size > MAX_LENGTH {
        return 0.0;
    }
    let mut before: Vec<usize> = Vec::new();
    let mut last: Vec<usize> = (0..=b.len()).collect();
    for (i, own) in a.iter().enumerate() {
        let mut line = vec![i + 1];
        for (j, other) in b.iter().enumerate() {
            let changed = last[j] + usize::from(own != other);
            let mut best = changed.min(last[j + 1] + 1).min(line[j] + 1);
            if i > 0 && j > 0 && *own == b[j - 1] && a[i - 1] == *other {
                best = best.min(before[j - 1] + 1);
            }
            line.push(best);
        }
        before = std::mem::replace(&mut last, line);
    }
    1.0 - last[b.len()] as f64 / size as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closeness_counts_typos() {
        let score = |a: &str, b: &str| {
            let chars = |own: &str| own.chars().collect::<Vec<_>>();
            closeness(&chars(a), &chars(b))
        };
        assert_eq!(score("виноград", "виноград"), 1.0);
        assert_eq!(score("grapes", "graes"), 1.0 - 1.0 / 6.0);
        // Две соседние буквы местами — одна ошибка.
        assert_eq!(score("банан", "бнаан"), 0.8);
        assert_eq!(score("", "а"), 0.0);
    }
}
