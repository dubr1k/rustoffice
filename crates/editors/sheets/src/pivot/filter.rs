//! Отбор групп по условию: по подписи, по дате, по итогу и первые по итогу.

use std::collections::{HashMap, HashSet};

use ro_calc::Value;
use ro_calc::datetime::OFFSET_1904;
use ro_i18n::Phrase;

use super::arrange::Words;
use super::{PivotField, PivotItem, PivotPeriod, PivotTable};
use crate::EditError;

pub(super) const WRONG_RULE: Phrase = Phrase::new(
    "условие отбора не подходит этому полю сводной",
    "the filter condition does not fit this pivot field",
);

/// Сравнение в условии. Текстовые виды подходят только подписям.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum PivotTest {
    Equal,
    NotEqual,
    Greater,
    GreaterEqual,
    Less,
    LessEqual,
    Between,
    NotBetween,
    Begins,
    NotBegins,
    Ends,
    NotEnds,
    Contains,
    NotContains,
}

impl PivotTest {
    pub const ALL: [Self; 14] = [
        Self::Equal,
        Self::NotEqual,
        Self::Begins,
        Self::NotBegins,
        Self::Ends,
        Self::NotEnds,
        Self::Contains,
        Self::NotContains,
        Self::Greater,
        Self::GreaterEqual,
        Self::Less,
        Self::LessEqual,
        Self::Between,
        Self::NotBetween,
    ];

    /// Сравнивает часть текста, а не величину.
    pub fn is_textual(self) -> bool {
        matches!(
            self,
            Self::Begins
                | Self::NotBegins
                | Self::Ends
                | Self::NotEnds
                | Self::Contains
                | Self::NotContains
        )
    }

    /// Нужна ли вторая граница.
    pub fn has_second(self) -> bool {
        matches!(self, Self::Between | Self::NotBetween)
    }

    pub fn title(self) -> Phrase {
        match self {
            Self::Equal => Phrase::new("равно", "equals"),
            Self::NotEqual => Phrase::new("не равно", "does not equal"),
            Self::Greater => Phrase::new("больше", "is greater than"),
            Self::GreaterEqual => Phrase::new("не меньше", "is at least"),
            Self::Less => Phrase::new("меньше", "is less than"),
            Self::LessEqual => Phrase::new("не больше", "is at most"),
            Self::Between => Phrase::new("между", "is between"),
            Self::NotBetween => Phrase::new("не между", "is not between"),
            Self::Begins => Phrase::new("начинается с", "begins with"),
            Self::NotBegins => Phrase::new("не начинается с", "does not begin with"),
            Self::Ends => Phrase::new("заканчивается на", "ends with"),
            Self::NotEnds => Phrase::new("не заканчивается на", "does not end with"),
            Self::Contains => Phrase::new("содержит", "contains"),
            Self::NotContains => Phrase::new("не содержит", "does not contain"),
        }
    }

    fn numbers(self, own: f64, first: f64, second: f64) -> bool {
        let (low, high) = (first.min(second), first.max(second));
        match self {
            Self::Equal => own == first,
            Self::NotEqual => own != first,
            Self::Greater => own > first,
            Self::GreaterEqual => own >= first,
            Self::Less => own < first,
            Self::LessEqual => own <= first,
            Self::Between => (low..=high).contains(&own),
            Self::NotBetween => !(low..=high).contains(&own),
            _ => false,
        }
    }

    /// Регистр значения не имеет.
    fn texts(self, own: &str, first: &str, second: &str) -> bool {
        let (own, first) = (own.to_lowercase(), first.to_lowercase());
        let second = second.to_lowercase();
        match self {
            Self::Equal => own == first,
            Self::NotEqual => own != first,
            Self::Greater => own > first,
            Self::GreaterEqual => own >= first,
            Self::Less => own < first,
            Self::LessEqual => own <= first,
            Self::Between => own >= first && own <= second,
            Self::NotBetween => own < first || own > second,
            Self::Begins => own.starts_with(&first),
            Self::NotBegins => !own.starts_with(&first),
            Self::Ends => own.ends_with(&first),
            Self::NotEnds => !own.ends_with(&first),
            Self::Contains => own.contains(&first),
            Self::NotContains => !own.contains(&first),
        }
    }
}

/// Сколько первых групп оставить.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum PivotTop {
    /// Столько групп. Равные последней тоже входят.
    #[default]
    Items,
    /// Группы, которые вместе дают эту долю общего итога.
    Percent,
    /// Группы, которые вместе дают эту сумму.
    Sum,
}

impl PivotTop {
    pub const ALL: [Self; 3] = [Self::Items, Self::Percent, Self::Sum];

    pub fn title(self) -> Phrase {
        match self {
            Self::Items => Phrase::new("групп", "items"),
            Self::Percent => Phrase::new("% итога", "% of the total"),
            Self::Sum => Phrase::new("в сумме", "in sum"),
        }
    }
}

/// Условие, которое оставляет часть групп поля. Итоги считаются без остальных.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum PivotRule {
    Label {
        test: PivotTest,
        first: String,
        second: String,
    },
    /// Границы — серийные номера дней.
    Date {
        test: PivotTest,
        first: f64,
        second: f64,
    },
    /// Отрезок времени, в который попадает дата.
    Period(PivotPeriod),
    /// Итог значения с этим номером.
    Value {
        value: usize,
        test: PivotTest,
        first: f64,
        second: f64,
    },
    Top {
        value: usize,
        count: f64,
        unit: PivotTop,
        is_bottom: bool,
    },
}

impl PivotRule {
    /// Значение сводной, по итогу которого идёт отбор.
    pub fn value(&self) -> Option<usize> {
        match self {
            Self::Value { value, .. } | Self::Top { value, .. } => Some(*value),
            Self::Label { .. } | Self::Date { .. } | Self::Period(_) => None,
        }
    }

    pub(super) fn set_value(&mut self, new: usize) {
        if let Self::Value { value, .. } | Self::Top { value, .. } = self {
            *value = new;
        }
    }

    /// Подходит ли условие полю и самой сводной.
    pub(super) fn check(&self, field: &PivotField, values: usize) -> Result<(), EditError> {
        let is_right = match self {
            Self::Label { first, .. } => !first.is_empty(),
            Self::Date { test, .. } => field.is_date && !test.is_textual(),
            Self::Period(_) => field.is_date,
            Self::Value { value, test, .. } => *value < values && !test.is_textual(),
            Self::Top { value, count, .. } => *value < values && *count > 0.0,
        };
        match is_right {
            true => Ok(()),
            false => Err(EditError::Rule(WRONG_RULE)),
        }
    }

    /// Остаётся ли группа по своей подписи. Условие по итогу здесь не видно.
    pub(super) fn keeps(&self, item: &PivotItem, text: &str, words: Words) -> bool {
        match self {
            Self::Label {
                test,
                first,
                second,
            } => {
                let number = |text: &str| text.trim().replace(',', ".").parse::<f64>().ok();
                // Числа сравниваются как числа: «9» меньше «10».
                let numbers = match (&item.value, number(first)) {
                    (Value::Number(own), Some(first)) if !test.is_textual() => {
                        Some((*own, first, number(second).unwrap_or(first)))
                    }
                    _ => None,
                };
                match numbers {
                    Some((own, first, second)) => test.numbers(own, first, second),
                    None => test.texts(text, first, second),
                }
            }
            Self::Date {
                test,
                first,
                second,
            } => match item.value {
                // Время дня на отбор по дате не влияет.
                Value::Number(own) => test.numbers(own.floor(), *first, *second),
                _ => false,
            },
            Self::Period(period) => match item.value {
                Value::Number(own) => {
                    let shift = if words.date_1904 { OFFSET_1904 } else { 0.0 };
                    period.has(own + shift, words.now)
                }
                _ => false,
            },
            Self::Value { .. } | Self::Top { .. } => true,
        }
    }

    /// Какие группы остаются по итогам. Порядок групп значения не имеет.
    pub(super) fn chosen(&self, totals: &[(usize, Option<f64>)]) -> HashSet<usize> {
        match self {
            Self::Value {
                test,
                first,
                second,
                ..
            } => totals
                .iter()
                .filter(|(_, total)| {
                    total.is_some_and(|total| test.numbers(total, *first, *second))
                })
                .map(|(item, _)| *item)
                .collect(),
            Self::Top {
                count,
                unit,
                is_bottom,
                ..
            } => {
                let known = totals.iter();
                let mut known: Vec<(usize, f64)> = known
                    .filter_map(|(item, total)| Some((*item, (*total)?)))
                    .collect();
                known.sort_by(|a, b| match is_bottom {
                    true => a.1.total_cmp(&b.1),
                    false => b.1.total_cmp(&a.1),
                });
                let end = match unit {
                    PivotTop::Items => {
                        let end = (*count as usize).min(known.len());
                        let last = end.checked_sub(1).map(|at| known[at].1);
                        let ties = known[end..].iter();
                        end + ties.take_while(|own| Some(own.1) == last).count()
                    }
                    PivotTop::Percent | PivotTop::Sum => {
                        let whole: f64 = known.iter().map(|own| own.1).sum();
                        let wanted = match unit {
                            PivotTop::Percent => whole * count / 100.0,
                            _ => *count,
                        };
                        let mut sum = 0.0;
                        let before = known.iter().take_while(|own| {
                            let is_short = sum < wanted;
                            sum += own.1;
                            is_short
                        });
                        before.count()
                    }
                };
                known[..end].iter().map(|own| own.0).collect()
            }
            Self::Label { .. } | Self::Date { .. } | Self::Period(_) => {
                totals.iter().map(|own| own.0).collect()
            }
        }
    }
}

impl PivotTable {
    /// Условия по итогу следуют за своим значением или уходят вместе с ним.
    pub(super) fn follow_values(&mut self, place: impl Fn(usize) -> Option<usize>) {
        for field in &mut self.fields {
            let Some(at) = field.rule.as_ref().and_then(PivotRule::value) else {
                continue;
            };
            match (place(at), &mut field.rule) {
                (Some(new), Some(rule)) => rule.set_value(new),
                _ => field.rule = None,
            }
        }
    }

    /// Какие значения полей убирает условие по подписи или дате.
    pub(super) fn rejected(
        &self,
        text: impl Fn(&PivotField, &PivotItem) -> String,
        words: Words,
    ) -> Vec<Vec<bool>> {
        let fields = self.fields.iter().enumerate();
        fields
            .map(|(at, field)| {
                let is_line = self.rows.contains(&at) || self.columns.contains(&at);
                let Some(rule) = field.rule.as_ref().filter(|_| is_line) else {
                    return Vec::new();
                };
                let items = field.items.iter();
                items
                    .map(|item| !rule.keeps(item, &text(field, item), words))
                    .collect()
            })
            .collect()
    }

    /// Оставляет записи групп, которые проходят условие по итогу. Внутреннее
    /// поле отбирается отдельно в каждой внешней группе.
    pub(super) fn sift(
        &self,
        places: &[Vec<usize>],
        mut records: Vec<usize>,
        total: impl Fn(&[usize], usize) -> Value,
    ) -> Vec<usize> {
        for axis in [&self.rows, &self.columns] {
            for (depth, field) in axis.iter().enumerate() {
                let rule = self.fields[*field].rule.as_ref();
                let Some((rule, value)) = rule.and_then(|own| Some((own, own.value()?))) else {
                    continue;
                };
                if value >= self.values.len() {
                    continue;
                }
                type Groups = HashMap<usize, Vec<usize>>;
                let mut parents: HashMap<Vec<usize>, Groups> = HashMap::new();
                for record in &records {
                    let path = axis[..depth].iter().map(|own| places[*own][*record]);
                    let groups = parents.entry(path.collect()).or_default();
                    let own = groups.entry(places[*field][*record]).or_default();
                    own.push(*record);
                }
                let mut kept = Vec::new();
                for groups in parents.into_values() {
                    let totals: Vec<(usize, Option<f64>)> = groups
                        .iter()
                        .map(|(item, own)| {
                            let number = match total(own, value) {
                                Value::Number(number) => Some(number),
                                _ => None,
                            };
                            (*item, number)
                        })
                        .collect();
                    let chosen = rule.chosen(&totals);
                    let groups = groups.into_iter();
                    let groups = groups.filter(|(item, _)| chosen.contains(item));
                    kept.extend(groups.flat_map(|(_, own)| own));
                }
                kept.sort_unstable();
                records = kept;
            }
        }
        records
    }
}

impl crate::Workbook {
    /// Дата, записанная текстом, серийным номером дня.
    pub fn date_of(&self, text: &str) -> Option<f64> {
        self.date_in(text, ro_i18n::Language::English)
    }

    /// День в записи 2026-05-01.
    pub fn iso_date(&self, serial: f64) -> String {
        let format = crate::NumberFormat::new("yyyy-mm-dd");
        let is_1904 = self.book.settings.date_1904;
        format
            .render(&Value::Number(serial), ro_i18n::Language::English, is_1904)
            .text
    }

    pub fn date_in(&self, text: &str, language: ro_i18n::Language) -> Option<f64> {
        let today = self.book.environment.now;
        match crate::parse_entry(text, language, today) {
            crate::Entry::Value {
                value: Value::Number(number),
                format: Some(_),
            } => Some(number.floor()),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn top(count: f64, unit: PivotTop, is_bottom: bool) -> Vec<usize> {
        let rule = PivotRule::Top {
            value: 0,
            count,
            unit,
            is_bottom,
        };
        let totals = [5.0, 40.0, 30.0, 30.0, 20.0].map(Some);
        let totals: Vec<_> = totals.into_iter().enumerate().collect();
        let mut found: Vec<usize> = rule.chosen(&totals).into_iter().collect();
        found.sort_unstable();
        found
    }

    #[test]
    fn best_groups_are_counted_like_in_excel() {
        assert_eq!(top(1.0, PivotTop::Items, false), [1]);
        // Две группы делят второе место.
        assert_eq!(top(2.0, PivotTop::Items, false), [1, 2, 3]);
        assert_eq!(top(2.0, PivotTop::Items, true), [0, 4]);
        // Половина от 125 набирается двумя группами.
        assert_eq!(top(50.0, PivotTop::Percent, false).len(), 2);
        assert_eq!(top(41.0, PivotTop::Sum, false).len(), 2);
        assert_eq!(top(99.0, PivotTop::Items, false).len(), 5);
    }

    #[test]
    fn labels_are_compared_as_text_or_numbers() {
        let keeps = |value: Value, test, first: &str| {
            let item = PivotItem {
                value,
                caption: None,
                is_hidden: false,
                is_collapsed: false,
                is_empty: false,
            };
            let text = match &item.value {
                Value::Text(text) => text.to_string(),
                Value::Number(number) => number.to_string(),
                _ => String::new(),
            };
            let rule = PivotRule::Label {
                test,
                first: first.to_owned(),
                second: String::new(),
            };
            let words = Words {
                language: ro_i18n::Language::English,
                date_1904: false,
                now: 0.0,
            };
            rule.keeps(&item, &text, words)
        };
        assert!(keeps(Value::text("Омск"), PivotTest::Begins, "ом"));
        assert!(keeps(Value::text("Омск"), PivotTest::NotContains, "в"));
        assert!(!keeps(Value::text("Омск"), PivotTest::Equal, "Ом"));
        assert!(keeps(Value::Number(9.0), PivotTest::Less, "10"));
        assert!(keeps(Value::Number(10.0), PivotTest::Ends, "0"));
    }
}
