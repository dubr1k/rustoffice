//! Группы дат от годов до секунд. Каждая группа — отдельное поле рядом со
//! столбцами источника, как в Excel.

use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap};

use ro_calc::Value;
use ro_calc::datetime::{Date, OFFSET_1904, from_serial, split_time, to_serial};
use ro_i18n::{Language, Phrase};

use super::steps::GroupBy;
use super::{PivotField, PivotRecords, PivotTable};
use crate::EditError;

pub(super) const NO_DATES: Phrase = Phrase::new(
    "группировать можно только столбец с датами",
    "only a column with dates can be grouped",
);
const HAS_DAYS: Phrase = Phrase::new(
    "сначала снимите с поля группы по несколько дней",
    "remove the groups of several days from the field first",
);
pub(super) const NOT_VALUE: Phrase = Phrase::new(
    "группу дат нельзя поставить в значения",
    "a date group cannot be placed in the values",
);

/// Часть даты. Порядок вариантов — от крупной к мелкой.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub enum DatePart {
    Years,
    Quarters,
    Months,
    Days,
    Hours,
    Minutes,
    Seconds,
}

/// День перед 1 января високосного 2000 года. Дни года нумеруются по нему,
/// поэтому 29 февраля есть всегда, как в Excel.
const LEAP: f64 = 36_525.0;

/// Группа по значениям столбца `base`.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PivotGroup {
    pub base: String,
    pub by: GroupBy,
}

impl DatePart {
    pub const ALL: [Self; 7] = [
        Self::Years,
        Self::Quarters,
        Self::Months,
        Self::Days,
        Self::Hours,
        Self::Minutes,
        Self::Seconds,
    ];
    /// Части календаря без дней и времени.
    pub const CALENDAR: [Self; 3] = [Self::Years, Self::Quarters, Self::Months];

    /// Имя в описании сводной Excel.
    pub fn name(self) -> &'static str {
        match self {
            Self::Years => "years",
            Self::Quarters => "quarters",
            Self::Months => "months",
            Self::Days => "days",
            Self::Hours => "hours",
            Self::Minutes => "minutes",
            Self::Seconds => "seconds",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|own| own.name() == name)
    }

    pub fn title(self) -> Phrase {
        match self {
            Self::Years => Phrase::new("Годы", "Years"),
            Self::Quarters => Phrase::new("Кварталы", "Quarters"),
            Self::Months => Phrase::new("Месяцы", "Months"),
            Self::Days => Phrase::new("Дни", "Days"),
            Self::Hours => Phrase::new("Часы", "Hours"),
            Self::Minutes => Phrase::new("Минуты", "Minutes"),
            Self::Seconds => Phrase::new("Секунды", "Seconds"),
        }
    }

    /// Номер первой группы: часы, минуты и секунды идут с нуля.
    pub fn first(self) -> usize {
        match self {
            Self::Hours | Self::Minutes | Self::Seconds => 0,
            _ => 1,
        }
    }

    /// Подпись группы: «янв», «Кв-л2», «2026», «05.янв».
    pub fn label(self, number: f64, language: Language) -> String {
        let place = number as usize;
        match self {
            Self::Years => format!("{place}"),
            Self::Quarters => format!("{}{place}", language.pick("Кв-л", "Qtr")),
            Self::Months => {
                let names = language.pick(
                    [
                        "янв", "фев", "мар", "апр", "май", "июн", "июл", "авг", "сен", "окт",
                        "ноя", "дек",
                    ],
                    [
                        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct",
                        "Nov", "Dec",
                    ],
                );
                let name = place.checked_sub(1).and_then(|at| names.get(at));
                name.copied().unwrap_or_default().to_owned()
            }
            Self::Days => {
                let Some(date) = from_serial(LEAP + number) else {
                    return String::new();
                };
                let month = Self::Months.label(f64::from(date.month), language);
                match language {
                    Language::Russian => format!("{:02}.{month}", date.day),
                    Language::English => format!("{}-{month}", date.day),
                }
            }
            Self::Hours => match language {
                Language::Russian => format!("{place:02}"),
                Language::English => {
                    let half = if place < 12 { "AM" } else { "PM" };
                    format!("{} {half}", (place + 11) % 12 + 1)
                }
            },
            Self::Minutes | Self::Seconds => format!(":{place:02}"),
        }
    }

    /// Группа даты. У пустой ячейки и текста её нет.
    pub(super) fn of(self, value: &Value, date_1904: bool) -> Value {
        let Value::Number(serial) = value else {
            return Value::Blank;
        };
        let (hours, minutes, seconds, _) = split_time(*serial);
        let time = match self {
            Self::Hours => Some(hours),
            Self::Minutes => Some(minutes),
            Self::Seconds => Some(seconds),
            _ => None,
        };
        if let Some(time) = time {
            return Value::Number(f64::from(time));
        }
        let shift = if date_1904 { OFFSET_1904 } else { 0.0 };
        let Some(date) = from_serial(serial + shift) else {
            return Value::Blank;
        };
        Value::Number(match self {
            Self::Years => f64::from(date.year),
            Self::Quarters => f64::from((date.month - 1) / 3 + 1),
            Self::Days => to_serial(Date { year: 2000, ..date }).max(LEAP + 1.0) - LEAP,
            _ => f64::from(date.month),
        })
    }

    /// Все группы столбца по порядку. Первой идёт группа пустых и ранних дат,
    /// последней — поздних: так их перечисляет Excel.
    pub fn domain(self, dates: &[Value], date_1904: bool) -> Vec<Value> {
        let fixed = |range: std::ops::RangeInclusive<u32>| range.map(f64::from).collect();
        let numbers: Vec<f64> = match self {
            Self::Quarters => fixed(1..=4),
            Self::Months => fixed(1..=12),
            Self::Days => fixed(1..=366),
            Self::Hours => fixed(0..=23),
            Self::Minutes | Self::Seconds => fixed(0..=59),
            Self::Years => {
                let years: BTreeSet<i64> = dates
                    .iter()
                    .filter_map(|own| match self.of(own, date_1904) {
                        Value::Number(year) => Some(year as i64),
                        _ => None,
                    })
                    .collect();
                match (years.first(), years.last()) {
                    (Some(first), Some(last)) => (*first..=*last).map(|own| own as f64).collect(),
                    _ => Vec::new(),
                }
            }
        };
        std::iter::once(Value::Blank)
            .chain(numbers.into_iter().map(Value::Number))
            .chain([Value::text(Self::LATE)])
            .collect()
    }

    /// Значение последней, всегда пустой группы.
    pub const LATE: &str = ">";
}

/// Столбцы источника и группы дат одним списком: по нему идут номера полей.
pub(super) struct View<'a> {
    pub names: Vec<String>,
    pub dates: Vec<bool>,
    pub columns: Vec<Cow<'a, [Value]>>,
    /// Сами значения столбцов, которые сложены в группы на своём же месте.
    originals: HashMap<usize, &'a [Value]>,
}

impl<'a> View<'a> {
    pub fn plain(records: &'a PivotRecords) -> Self {
        Self {
            names: records.names.clone(),
            dates: records.dates.clone(),
            columns: records
                .columns
                .iter()
                .map(|own| Cow::Borrowed(own.as_slice()))
                .collect(),
            originals: HashMap::new(),
        }
    }

    /// Значение для итога: группа его не меняет.
    pub fn value(&self, field: usize, record: usize) -> &Value {
        match self.originals.get(&field) {
            Some(own) => &own[record],
            None => &self.columns[field][record],
        }
    }

    pub fn len(&self) -> usize {
        self.columns.first().map_or(0, |own| own.len())
    }
}

fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

impl PivotTable {
    /// Группы дат сводной по порядку полей.
    pub fn groups(&self) -> impl Iterator<Item = (&str, &PivotGroup)> {
        self.fields
            .iter()
            .filter_map(|own| Some((own.name.as_str(), own.group.as_ref()?)))
    }

    /// Какими частями сгруппирован столбец.
    pub fn parts_of(&self, field: usize) -> Vec<DatePart> {
        let Some(own) = self.fields.get(field) else {
            return Vec::new();
        };
        let groups = self
            .groups()
            .filter(|(_, group)| same(&group.base, &own.name));
        groups.filter_map(|(_, group)| group.part()).collect()
    }

    /// Поля вместе с группами, посчитанными по датам источника. Группа
    /// исчезнувшего столбца пропадает вместе с ним.
    pub(super) fn view<'a>(&self, records: &'a PivotRecords, date_1904: bool) -> View<'a> {
        let mut output = View::plain(records);
        for own in &self.fields {
            if own.formula.is_some() {
                // Своих записей у вычисляемого поля нет.
                output.names.push(own.name.clone());
                output.dates.push(false);
                output.columns.push(Cow::Owned(Vec::new()));
                continue;
            }
            let (name, Some(group)) = (&own.name, &own.group) else {
                continue;
            };
            let base = records.names.iter().position(|own| same(own, &group.base));
            let Some(base) = base else {
                continue;
            };
            let values = group.values(&records.columns[base], date_1904);
            if same(name, &group.base) {
                // Прежние версии Excel группировали сам столбец.
                output.originals.insert(base, &records.columns[base]);
                output.columns[base] = Cow::Owned(values);
                output.dates[base] = false;
            } else {
                output.names.push(name.clone());
                output.dates.push(false);
                output.columns.push(Cow::Owned(values));
            }
        }
        output
    }

    /// Оставляет часть полей. Убранные уходят с осей, номера остальных
    /// сдвигаются. Возвращает новые номера.
    pub(super) fn keep_fields(
        &mut self,
        mut keeps: impl FnMut(&PivotField) -> bool,
    ) -> Vec<Option<usize>> {
        let mut places = Vec::with_capacity(self.fields.len());
        let mut next = 0;
        self.fields.retain(|own| {
            let keeps = keeps(own);
            places.push(keeps.then_some(next));
            next += usize::from(keeps);
            keeps
        });
        for axis in [&mut self.rows, &mut self.columns, &mut self.pages] {
            *axis = axis.iter().filter_map(|own| places[*own]).collect();
        }
        for value in &mut self.values {
            value.field = places[value.field].unwrap_or_default();
        }
        places
    }

    /// Группирует столбец этими частями. Пустой список снимает группировку. На
    /// оси группы встают на место столбца.
    pub(super) fn group(
        &mut self,
        field: usize,
        parts: &[DatePart],
        language: Language,
    ) -> Result<(), EditError> {
        let own = &self.fields[field];
        if own.group.as_ref().is_some_and(PivotGroup::is_days) {
            return Err(EditError::Rule(HAS_DAYS));
        }
        if !own.is_date || own.group.is_some() {
            return Err(EditError::Rule(NO_DATES));
        }
        let base = own.name.clone();
        let mut wanted: Vec<DatePart> = parts.to_vec();
        wanted.sort_unstable();
        wanted.dedup();
        let known = self.parts_of(field);
        let places = self.keep_fields(|own| {
            own.group.as_ref().is_none_or(|group| {
                let is_wanted = group.part().is_some_and(|own| wanted.contains(&own));
                !same(&group.base, &base) || is_wanted
            })
        });
        // Excel перечисляет группы от мелкой к крупной.
        let fresh = wanted.iter().rev().filter(|own| !known.contains(own));
        for part in fresh {
            let title = part.title().get(language);
            let name = format!("{title} ({base})");
            let free = |name: &String| self.fields.iter().all(|own| !same(&own.name, name));
            let mut names = std::iter::once(name.clone())
                .chain((2..).map(|number: u32| format!("{name}{number}")));
            let name = names.find(free).unwrap_or(name);
            self.fields.push(PivotField {
                group: Some(PivotGroup::date(&base, *part)),
                ..PivotField::new(&name)
            });
        }
        let base = places[field].unwrap_or(field);
        let of = |part: DatePart| {
            let mut all = self.fields.iter();
            all.position(|own| {
                let group = own.group.as_ref();
                group.is_some_and(|group| {
                    group.part() == Some(part) && same(&group.base, &self.fields[base].name)
                })
            })
        };
        let added: Vec<usize> = wanted
            .iter()
            .filter(|own| !known.contains(own))
            .filter_map(|own| of(*own))
            .collect();
        for axis in [&mut self.rows, &mut self.columns, &mut self.pages] {
            if let Some(at) = axis.iter().position(|own| *own == base)
                && !added.is_empty()
            {
                axis.splice(at..=at, added.iter().copied());
            }
        }
        Ok(())
    }

    /// Сводным с общими данными нужны одни и те же группы и вычисляемые поля.
    pub(super) fn adopt(&mut self, other: &Self) {
        let is_made = |own: &PivotField| own.is_derived() || own.formula.is_some();
        let wanted: Vec<&PivotField> = other.fields.iter().filter(|own| is_made(own)).collect();
        let mut places = Vec::with_capacity(self.fields.len());
        let mut fields = Vec::new();
        for own in &self.fields {
            let known = wanted.iter().find(|known| same(&known.name, &own.name));
            let keeps = !is_made(own) || known.is_some();
            places.push(keeps.then_some(fields.len()));
            if keeps {
                let mut new = PivotField {
                    formula: known.and_then(|known| known.formula.clone()),
                    ..own.clone()
                };
                if let Some(known) = known.filter(|own| own.is_derived()) {
                    new.group.clone_from(&known.group);
                }
                if !is_made(own) {
                    // Диапазоны на месте самого столбца.
                    let mut all = other.fields.iter();
                    let same = all.find(|known| same(&known.name, &own.name));
                    let group = same.and_then(|known| known.group.clone());
                    if new.group != group {
                        new.group = group;
                        new.items.clear();
                    }
                }
                fields.push(new);
            }
        }
        for made in wanted {
            if !fields.iter().any(|own| same(&own.name, &made.name)) {
                fields.push(PivotField {
                    group: made.group.clone(),
                    formula: made.formula.clone(),
                    has_subtotal: made.formula.is_none(),
                    order: made.order,
                    ..PivotField::new(&made.name)
                });
            }
        }
        // Порядок полей берём у сводной, которую правили.
        let order = |own: &PivotField| {
            let mut all = other.fields.iter();
            all.position(|known| same(&known.name, &own.name))
                .unwrap_or(usize::MAX)
        };
        let mut sorted: Vec<usize> = (0..fields.len()).collect();
        sorted.sort_by_key(|at| order(&fields[*at]));
        let mut after = vec![0; fields.len()];
        for (place, at) in sorted.iter().enumerate() {
            after[*at] = place;
        }
        let find = |own: &usize| places.get(*own).copied().flatten().map(|at| after[at]);
        for axis in [&mut self.rows, &mut self.columns, &mut self.pages] {
            *axis = axis.iter().filter_map(find).collect();
        }
        self.values.retain_mut(|value| {
            let place = find(&value.field);
            value.field = place.unwrap_or_default();
            place.is_some()
        });
        self.fields = sorted.into_iter().map(|at| fields[at].clone()).collect();
    }
}
