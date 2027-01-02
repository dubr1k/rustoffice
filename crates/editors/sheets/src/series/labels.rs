//! Тексты с номером, месяцы и дни недели.

use ro_calc::datetime::{month_names, month_short_names, weekday_names, weekday_short_names};
use ro_i18n::Language;

/// Длиннее номера не считаются: это уже идентификатор, а не счётчик.
const MAX_DIGITS: usize = 15;

const QUARTERS: [&str; 6] = ["q", "qtr", "quarter", "кв", "кв.", "квартал"];

struct Label<'a> {
    prefix: &'a str,
    number: i64,
    /// Ширина с ведущими нулями, иначе ноль.
    width: usize,
    suffix: &'a str,
}

/// Номер в конце текста, а если его там нет, то в начале.
fn label(text: &str) -> Option<Label<'_>> {
    let is_digit = |symbol: char| symbol.is_ascii_digit();
    let head = text.trim_end_matches(is_digit).len();
    let (prefix, digits, suffix) = match head < text.len() {
        true => (&text[..head], &text[head..], ""),
        false => {
            let rest = text.trim_start_matches(is_digit);
            ("", &text[..text.len() - rest.len()], rest)
        }
    };
    if digits.is_empty() || digits.len() > MAX_DIGITS {
        return None;
    }
    Some(Label {
        prefix,
        number: digits.parse().ok()?,
        width: match digits.len() > 1 && digits.starts_with('0') {
            true => digits.len(),
            false => 0,
        },
        suffix,
    })
}

/// Сколько первых текстов различаются только номером.
pub(super) fn common_labels(texts: &[&str]) -> usize {
    let labels: Vec<Label<'_>> = texts.iter().map_while(|text| label(text)).collect();
    let same =
        |other: &&Label<'_>| other.prefix == labels[0].prefix && other.suffix == labels[0].suffix;
    labels.iter().take_while(same).count()
}

/// Постоянный шаг между соседними номерами.
fn steady(numbers: &[i64]) -> Option<i64> {
    let step = match numbers {
        [_] => 1,
        [first, second, ..] => second.checked_sub(*first)?,
        [] => return None,
    };
    let is_even = numbers
        .windows(2)
        .all(|pair| pair[1].checked_sub(pair[0]) == Some(step));
    is_even.then_some(step)
}

pub(super) struct Counter {
    prefix: String,
    suffix: String,
    width: usize,
    first: i64,
    step: i64,
    is_quarter: bool,
}

impl Counter {
    pub fn new(texts: &[&str], step: Option<i64>) -> Option<Self> {
        let labels: Vec<Label<'_>> = texts
            .iter()
            .map(|text| label(text))
            .collect::<Option<_>>()?;
        let numbers: Vec<i64> = labels.iter().map(|label| label.number).collect();
        let first = labels.first()?;
        let word = match first.prefix.is_empty() {
            true => first.suffix.split_whitespace().next().unwrap_or_default(),
            false => first.prefix.trim(),
        };
        let is_quarter = QUARTERS.contains(&word.to_lowercase().as_str())
            && numbers.iter().all(|number| (1..=4).contains(number));
        // После четвёртого квартала идёт первый, разность тоже по кругу.
        let own = match is_quarter {
            true => cyclic(&numbers, 4),
            false => steady(&numbers),
        };
        Some(Self {
            prefix: first.prefix.to_owned(),
            suffix: first.suffix.to_owned(),
            width: labels.iter().map(|label| label.width).max().unwrap_or(0),
            first: first.number,
            step: step.or(own)?,
            is_quarter,
        })
    }

    pub fn at(&self, order: i64) -> String {
        let number = self.first.saturating_add(order.saturating_mul(self.step));
        let number = match self.is_quarter {
            true => (number - 1).rem_euclid(4) as u64 + 1,
            // Excel не пишет минус перед номером, ряд отражается от нуля.
            false => number.unsigned_abs(),
        };
        let Self {
            prefix,
            suffix,
            width,
            ..
        } = self;
        format!("{prefix}{number:0width$}{suffix}")
    }
}

fn cyclic(numbers: &[i64], length: i64) -> Option<i64> {
    let steps: Vec<i64> = numbers
        .windows(2)
        .map(|pair| (pair[1] - pair[0]).rem_euclid(length))
        .collect();
    let step = steps.first().copied().unwrap_or(1);
    steps.iter().all(|other| *other == step).then_some(step)
}

fn lists() -> [Vec<&'static str>; 8] {
    let [russian, english] = [Language::Russian, Language::English].map(|language| {
        [
            month_names(language).to_vec(),
            month_short_names(language).to_vec(),
            weekday_names(language).to_vec(),
            weekday_short_names(language).to_vec(),
        ]
    });
    let [a, b, c, d] = russian;
    let [e, f, g, h] = english;
    [a, b, c, d, e, f, g, h]
}

fn position(list: &[&str], text: &str) -> Option<i64> {
    let text = text.trim().to_lowercase();
    let found = list.iter().position(|name| name.to_lowercase() == text)?;
    Some(found as i64)
}

/// Места текстов в списке месяцев или дней недели, если все они из одного.
pub(crate) fn places(texts: &[&str]) -> Option<Vec<i64>> {
    lists().into_iter().find_map(|list| {
        let own = texts.iter().map(|text| position(&list, text));
        own.collect::<Option<Vec<_>>>()
            .filter(|own| !own.is_empty())
    })
}

/// Сколько первых текстов входят в один список месяцев или дней.
pub(super) fn common_names(texts: &[&str]) -> usize {
    let length = |list: Vec<&str>| {
        let known = texts
            .iter()
            .take_while(|text| position(&list, text).is_some());
        known.count()
    };
    lists().map(length).into_iter().max().unwrap_or(0)
}

#[derive(Clone, Copy)]
enum Case {
    Lower,
    Upper,
    Title,
}

pub(super) struct Names {
    list: Vec<&'static str>,
    first: i64,
    step: i64,
    case: Case,
}

impl Names {
    pub fn new(texts: &[&str], step: Option<i64>) -> Option<Self> {
        let (list, places) = lists().into_iter().find_map(|list| {
            let places: Option<Vec<i64>> = texts.iter().map(|text| position(&list, text)).collect();
            Some((list, places?))
        })?;
        let sample = texts.first()?.trim();
        let mut symbols = sample.chars();
        let is_capital = symbols.next().is_some_and(char::is_uppercase);
        let is_rest_capital = symbols.next().is_some_and(char::is_uppercase);
        Some(Self {
            first: *places.first()?,
            step: step.or(cyclic(&places, list.len() as i64))?,
            case: match (is_capital, is_rest_capital) {
                (true, true) => Case::Upper,
                (true, false) => Case::Title,
                (false, _) => Case::Lower,
            },
            list,
        })
    }

    pub fn at(&self, order: i64) -> String {
        let place = self.first.saturating_add(order.saturating_mul(self.step));
        let name = self.list[place.rem_euclid(self.list.len() as i64) as usize];
        match self.case {
            Case::Lower => name.to_lowercase(),
            Case::Upper => name.to_uppercase(),
            Case::Title => {
                let mut symbols = name.chars();
                let first = symbols.next().into_iter().flat_map(char::to_uppercase);
                first.chain(symbols).collect()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_names_and_quarters() {
        let next = |texts: &[&str]| {
            let count = texts.len() as i64;
            match Names::new(texts, None) {
                Some(names) => names.at(count),
                None => Counter::new(texts, None).map_or(String::new(), |own| own.at(count)),
            }
        };
        assert_eq!(next(&["Счёт 009"]), "Счёт 010");
        assert_eq!(next(&["1 этаж"]), "2 этаж");
        assert_eq!(next(&["Кв4"]), "Кв1");
        assert_eq!(next(&["Лист 2", "Лист 4"]), "Лист 6");
        assert_eq!(next(&["Декабрь"]), "Январь");
        assert_eq!(next(&["апр", "май"]), "июн");
        assert_eq!(next(&["Пн", "Ср"]), "Пт");
        assert_eq!(next(&["FRI"]), "SAT");
        assert_eq!(next(&["итог"]), "");
        assert_eq!(common_names(&["Пн", "Вт", "итог"]), 2);
    }
}
