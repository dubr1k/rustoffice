//! Условие одного столбца: список значений, сравнение, первые строки,
//! среднее, квартал или пустые ячейки.

use std::collections::BTreeSet;

use ro_calc::{Relation, Value, general_text};
use ro_i18n::{Language, Phrase, tr};

use super::{DateGroup, calendar, quarters};
use crate::{EditError, Entry, parse_entry};

const VALUE: Phrase = Phrase::new(
    "укажите значение условия: число, дату или текст без знака равенства",
    "enter the condition value: a number, a date or text without an equals sign",
);
const COUNT: Phrase = Phrase::new(
    "число строк — от 1 до 500, процент — от 1 до 100, квартал — от 1 до 4",
    "the number of rows is 1 to 500, the percentage is 1 to 100, the quarter is 1 to 4",
);

/// Сравнение со значением, записанным как в Excel: число с точкой, дата
/// порядковым номером, в тексте действуют `*`, `?` и `~`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Test {
    pub relation: Relation,
    /// Из одних пробелов означает пустую ячейку.
    pub operand: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Join {
    And,
    Or,
}

impl Join {
    pub fn title(self) -> Phrase {
        match self {
            Self::And => Phrase::new("и", "and"),
            Self::Or => Phrase::new("или", "or"),
        }
    }
}

/// Наибольшие или наименьшие числа столбца. Равные последнему тоже остаются.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Top {
    pub count: u32,
    pub is_percent: bool,
    pub is_bottom: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ColumnFilter {
    Values {
        list: BTreeSet<String>,
        /// Без группы сравниваем значения целиком.
        group: Option<DateGroup>,
    },
    Tests {
        first: Test,
        second: Option<(Join, Test)>,
    },
    Top(Top),
    Average {
        is_above: bool,
    },
    /// Квартал любого года.
    Quarter(u32),
    Blank,
}

impl ColumnFilter {
    pub fn values(list: BTreeSet<String>) -> Self {
        Self::Values { list, group: None }
    }

    pub fn group(&self) -> Option<DateGroup> {
        match self {
            Self::Values { group, .. } => *group,
            _ => None,
        }
    }

    /// Сколько значений хранит условие.
    pub(super) fn size(&self) -> usize {
        match self {
            Self::Values { list, .. } => list.len(),
            _ => 1,
        }
    }

    /// Соединяет два простых сравнения. Больше двух Excel не хранит.
    pub fn joined(self, join: Join, other: Self) -> Option<Self> {
        match (self, other) {
            (
                Self::Tests {
                    first,
                    second: None,
                },
                Self::Tests {
                    first: other,
                    second: None,
                },
            ) => Some(Self::Tests {
                first,
                second: Some((join, other)),
            }),
            _ => None,
        }
    }

    /// Условия в том виде, в каком их выбирают в окне. `None` у списка.
    pub fn rules(&self) -> Option<Vec<(FilterKind, String)>> {
        Some(match self {
            Self::Values { .. } => return None,
            Self::Tests { first, second } => {
                let second = second.iter().map(|(_, test)| test);
                std::iter::once(first).chain(second).map(kind).collect()
            }
            Self::Top(top) => {
                let kind = match (top.is_bottom, top.is_percent) {
                    (false, false) => FilterKind::Top,
                    (true, false) => FilterKind::Bottom,
                    (false, true) => FilterKind::TopPercent,
                    (true, true) => FilterKind::BottomPercent,
                };
                vec![(kind, top.count.to_string())]
            }
            Self::Average { is_above: true } => vec![(FilterKind::AboveAverage, String::new())],
            Self::Average { is_above: false } => vec![(FilterKind::BelowAverage, String::new())],
            Self::Quarter(quarter) => vec![(FilterKind::Quarter, quarter.to_string())],
            Self::Blank => vec![(FilterKind::Blank, String::new())],
        })
    }

    pub(super) fn check(&self) -> Result<(), EditError> {
        let is_plain = |text: &str| {
            !text.is_empty() && text.len() <= 1024 && !text.chars().any(char::is_control)
        };
        match self {
            Self::Values { list, group } => {
                let folded: BTreeSet<String> = list.iter().map(|s| s.to_lowercase()).collect();
                if list.is_empty()
                    || !list.iter().all(|value| is_plain(value))
                    || folded.len() != list.len()
                {
                    return Err(EditError::Locked(super::COLUMN));
                }
                if group.is_some_and(|group| !group.accepts(list)) {
                    return Err(EditError::Locked(calendar::CALENDAR));
                }
            }
            Self::Tests { first, second } => {
                let second = second.iter().map(|(_, test)| test);
                if !std::iter::once(first)
                    .chain(second)
                    .all(|test| is_plain(&test.operand))
                {
                    return Err(EditError::Rule(VALUE));
                }
            }
            Self::Top(top) => {
                let limit = if top.is_percent { 100 } else { 500 };
                if !(1..=limit).contains(&top.count) {
                    return Err(EditError::Rule(COUNT));
                }
            }
            Self::Quarter(quarter) => {
                if !(1..=4).contains(quarter) {
                    return Err(EditError::Rule(COUNT));
                }
            }
            Self::Average { .. } | Self::Blank => {}
        }
        Ok(())
    }

    /// Условие словами. `show` записывает число так, как его показывает столбец.
    pub(super) fn describe(&self, language: Language, show: &dyn Fn(&str) -> String) -> String {
        if let Self::Values { list, group } = self {
            let list: Vec<String> = match group {
                Some(_) => quarters::folded(list),
                None => list.iter().cloned().collect(),
            };
            return format!("= {}", list.join(", "));
        }
        let rules = self.rules().unwrap_or_default().into_iter();
        let texts: Vec<String> = rules
            .map(|(kind, value)| kind.phrase(&value, language, show))
            .collect();
        let join = match self {
            Self::Tests {
                second: Some((join, _)),
                ..
            } => *join,
            _ => Join::And,
        };
        texts.join(&format!(" {} ", join.title().get(language)))
    }
}

/// Вид условия в списке окна и в запросе агента.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterKind {
    Equal,
    NotEqual,
    Greater,
    GreaterOrEqual,
    Less,
    LessOrEqual,
    Between,
    Contains,
    NotContains,
    Begins,
    Ends,
    Top,
    Bottom,
    TopPercent,
    BottomPercent,
    AboveAverage,
    BelowAverage,
    Quarter,
    Blank,
    NotBlank,
}

impl FilterKind {
    pub const ALL: [Self; 20] = [
        Self::Equal,
        Self::NotEqual,
        Self::Greater,
        Self::GreaterOrEqual,
        Self::Less,
        Self::LessOrEqual,
        Self::Between,
        Self::Contains,
        Self::NotContains,
        Self::Begins,
        Self::Ends,
        Self::Top,
        Self::Bottom,
        Self::TopPercent,
        Self::BottomPercent,
        Self::AboveAverage,
        Self::BelowAverage,
        Self::Quarter,
        Self::Blank,
        Self::NotBlank,
    ];

    /// Имя в запросах. Общие виды названы как у условного форматирования.
    pub fn name(self) -> &'static str {
        match self {
            Self::Equal => "equal",
            Self::NotEqual => "not_equal",
            Self::Greater => "greater",
            Self::GreaterOrEqual => "greater_or_equal",
            Self::Less => "less",
            Self::LessOrEqual => "less_or_equal",
            Self::Between => "between",
            Self::Contains => "contains",
            Self::NotContains => "not_contains",
            Self::Begins => "begins",
            Self::Ends => "ends",
            Self::Top => "top",
            Self::Bottom => "bottom",
            Self::TopPercent => "top_percent",
            Self::BottomPercent => "bottom_percent",
            Self::AboveAverage => "above_average",
            Self::BelowAverage => "below_average",
            Self::Quarter => "quarter",
            Self::Blank => "blank",
            Self::NotBlank => "not_blank",
        }
    }

    pub fn title(self) -> Phrase {
        match self {
            Self::Equal => Phrase::new("Равно", "Equal to"),
            Self::NotEqual => Phrase::new("Не равно", "Not equal to"),
            Self::Greater => Phrase::new("Больше", "Greater than"),
            Self::GreaterOrEqual => Phrase::new("Не меньше", "At least"),
            Self::Less => Phrase::new("Меньше", "Less than"),
            Self::LessOrEqual => Phrase::new("Не больше", "At most"),
            Self::Between => Phrase::new("Между", "Between"),
            Self::Contains => Phrase::new("Содержит", "Contains"),
            Self::NotContains => Phrase::new("Не содержит", "Does not contain"),
            Self::Begins => Phrase::new("Начинается с", "Begins with"),
            Self::Ends => Phrase::new("Заканчивается на", "Ends with"),
            Self::Top => Phrase::new("Наибольшие, строк", "Top rows"),
            Self::Bottom => Phrase::new("Наименьшие, строк", "Bottom rows"),
            Self::TopPercent => Phrase::new("Наибольшие, %", "Top percent"),
            Self::BottomPercent => Phrase::new("Наименьшие, %", "Bottom percent"),
            Self::AboveAverage => Phrase::new("Выше среднего", "Above average"),
            Self::BelowAverage => Phrase::new("Ниже среднего", "Below average"),
            Self::Quarter => Phrase::new("Квартал любого года", "Quarter of any year"),
            Self::Blank => Phrase::new("Пустые", "Blank"),
            Self::NotBlank => Phrase::new("Непустые", "Not blank"),
        }
    }

    /// Сколько значений нужно условию.
    pub fn inputs(self) -> usize {
        match self {
            Self::Between => 2,
            Self::AboveAverage | Self::BelowAverage | Self::Blank | Self::NotBlank => 0,
            _ => 1,
        }
    }

    /// Можно ли соединить условие со вторым.
    pub fn is_test(self) -> bool {
        self.relation().is_some() || matches!(self, Self::Contains | Self::NotContains)
    }

    fn relation(self) -> Option<Relation> {
        Some(match self {
            Self::Equal | Self::Begins | Self::Ends => Relation::Equal,
            Self::NotEqual | Self::NotBlank => Relation::NotEqual,
            Self::Greater => Relation::Greater,
            Self::GreaterOrEqual => Relation::GreaterEqual,
            Self::Less => Relation::Less,
            Self::LessOrEqual => Relation::LessEqual,
            _ => return None,
        })
    }

    /// Собирает условие из набранных значений. `today` нужен датам без года.
    pub fn build(
        self,
        first: &str,
        second: &str,
        language: Language,
        today: f64,
    ) -> Result<ColumnFilter, EditError> {
        let test = |relation, operand| ColumnFilter::Tests {
            first: Test { relation, operand },
            second: None,
        };
        let typed = |text: &str| match parse_entry(text.trim(), language, today) {
            Entry::Value {
                value: Value::Number(number),
                ..
            } => Ok(general_text(number)),
            Entry::Value { .. } => Ok(text.trim().to_owned()),
            Entry::Empty | Entry::Formula(_) => Err(EditError::Rule(VALUE)),
        };
        let part = || match first.is_empty() {
            true => Err(EditError::Rule(VALUE)),
            false => Ok(escape(first)),
        };
        let count = || {
            let count = first.trim().parse::<u32>();
            count.map_err(|_| EditError::Rule(COUNT))
        };
        let top = |is_bottom, is_percent| -> Result<ColumnFilter, EditError> {
            Ok(ColumnFilter::Top(Top {
                count: count()?,
                is_percent,
                is_bottom,
            }))
        };
        let built = match self {
            Self::Equal
            | Self::NotEqual
            | Self::Greater
            | Self::GreaterOrEqual
            | Self::Less
            | Self::LessOrEqual => {
                let relation = self.relation().unwrap_or(Relation::Equal);
                test(relation, typed(first)?)
            }
            Self::Between => ColumnFilter::Tests {
                first: Test {
                    relation: Relation::GreaterEqual,
                    operand: typed(first)?,
                },
                second: Some((
                    Join::And,
                    Test {
                        relation: Relation::LessEqual,
                        operand: typed(second)?,
                    },
                )),
            },
            Self::Contains => test(Relation::Equal, format!("*{}*", part()?)),
            Self::NotContains => test(Relation::NotEqual, format!("*{}*", part()?)),
            Self::Begins => test(Relation::Equal, format!("{}*", part()?)),
            Self::Ends => test(Relation::Equal, format!("*{}", part()?)),
            Self::Top => top(false, false)?,
            Self::Bottom => top(true, false)?,
            Self::TopPercent => top(false, true)?,
            Self::BottomPercent => top(true, true)?,
            Self::AboveAverage => ColumnFilter::Average { is_above: true },
            Self::BelowAverage => ColumnFilter::Average { is_above: false },
            Self::Quarter => ColumnFilter::Quarter(count()?),
            Self::Blank => ColumnFilter::Blank,
            Self::NotBlank => test(Relation::NotEqual, " ".into()),
        };
        built.check()?;
        Ok(built)
    }

    fn phrase(self, value: &str, language: Language, show: &dyn Fn(&str) -> String) -> String {
        let sign = match self {
            Self::Equal => "=",
            Self::NotEqual => "≠",
            Self::Greater => ">",
            Self::GreaterOrEqual => "≥",
            Self::Less => "<",
            Self::LessOrEqual => "≤",
            Self::Top => return tr!(language, "наибольшие {value}", "top {value}"),
            Self::Bottom => return tr!(language, "наименьшие {value}", "bottom {value}"),
            Self::TopPercent => return tr!(language, "наибольшие {value}%", "top {value}%"),
            Self::BottomPercent => {
                return tr!(language, "наименьшие {value}%", "bottom {value}%");
            }
            Self::Quarter => {
                return tr!(
                    language,
                    "квартал {value} любого года",
                    "quarter {value} of any year"
                );
            }
            _ => {
                let title = self.title().get(language).to_lowercase();
                return match value.is_empty() {
                    true => title,
                    false => tr!(language, "{title} «{value}»", "{title} “{value}”"),
                };
            }
        };
        format!("{sign} {}", show(value))
    }
}

/// Какое из условий списка записано сравнением с образцом.
fn kind(test: &Test) -> (FilterKind, String) {
    let text = &test.operand;
    let plain = match test.relation {
        Relation::Equal => FilterKind::Equal,
        Relation::NotEqual if text.trim().is_empty() => {
            return (FilterKind::NotBlank, String::new());
        }
        Relation::NotEqual => FilterKind::NotEqual,
        Relation::Greater => FilterKind::Greater,
        Relation::GreaterEqual => FilterKind::GreaterOrEqual,
        Relation::Less => FilterKind::Less,
        Relation::LessEqual => FilterKind::LessOrEqual,
    };
    if !matches!(plain, FilterKind::Equal | FilterKind::NotEqual) {
        return (plain, text.clone());
    }
    let head = text.strip_prefix('*');
    let body = head.unwrap_or(text);
    let tail = body.strip_suffix('*').filter(|rest| {
        // Звёздочка после нечётного числа тильд — обычный символ.
        let marks = rest.len() - rest.trim_end_matches('~').len();
        marks % 2 == 0
    });
    let kind = match (plain, head, tail) {
        (FilterKind::Equal, Some(_), Some(_)) => FilterKind::Contains,
        (FilterKind::NotEqual, Some(_), Some(_)) => FilterKind::NotContains,
        (FilterKind::Equal, None, Some(_)) => FilterKind::Begins,
        (FilterKind::Equal, Some(_), None) => FilterKind::Ends,
        _ => return (plain, text.clone()),
    };
    match unescape(tail.unwrap_or(body)).filter(|part| !part.is_empty()) {
        Some(part) => (kind, part),
        None => (plain, text.clone()),
    }
}

fn escape(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    for symbol in text.chars() {
        if matches!(symbol, '*' | '?' | '~') {
            output.push('~');
        }
        output.push(symbol);
    }
    output
}

/// `None`, если внутри остались подстановочные знаки.
fn unescape(text: &str) -> Option<String> {
    let mut output = String::with_capacity(text.len());
    let mut symbols = text.chars();
    while let Some(symbol) = symbols.next() {
        output.push(match symbol {
            '*' | '?' => return None,
            '~' => symbols
                .next()
                .filter(|next| matches!(next, '*' | '?' | '~'))?,
            other => other,
        });
    }
    Some(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conditions_read_back_as_they_were_typed() {
        for (kind, text, operand) in [
            (FilterKind::Contains, "5*", "*5~**"),
            (FilterKind::NotContains, "а~", "*а~~*"),
            (FilterKind::Begins, "Чай", "Чай*"),
            (FilterKind::Ends, "?", "*~?"),
            (FilterKind::Greater, "1500,5", "1500.5"),
            (FilterKind::Less, "01.02.2026", "46054"),
        ] {
            let built = kind.build(text, "", Language::Russian, 46_000.0).unwrap();
            let ColumnFilter::Tests { first, second } = &built else {
                panic!("{built:?}");
            };
            assert_eq!((first.operand.as_str(), second), (operand, &None));
            let rules = built.rules().unwrap();
            assert_eq!(rules[0].0, kind);
            if first.relation == Relation::Equal || first.relation == Relation::NotEqual {
                assert_eq!(rules[0].1, text);
            }
        }
        for (kind, text) in [
            (FilterKind::Top, "0"),
            (FilterKind::TopPercent, "101"),
            (FilterKind::Quarter, "5"),
            (FilterKind::Equal, "=A1"),
            (FilterKind::Contains, ""),
        ] {
            assert!(kind.build(text, "", Language::Russian, 46_000.0).is_err());
        }
    }
}
