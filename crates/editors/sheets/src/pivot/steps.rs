//! Из чего сложена группа поля: часть даты, диапазон чисел или дней, набор
//! значений, который выбрал пользователь.

use std::collections::HashMap;

use ro_calc::Value;
use ro_i18n::{Language, Phrase, tr};

use super::group::DatePart;
use super::records::Key;
use super::{PivotField, PivotGroup, PivotRecords, PivotTable};
use crate::{EditError, NumberFormat};

const NOT_NUMBERS: Phrase = Phrase::new(
    "диапазоны строятся только по столбцу с числами",
    "ranges need a column with numbers",
);
const WRONG_DAYS: Phrase = Phrase::new(
    "в группе должно быть целое число дней, не меньше двух",
    "a group needs a whole number of days, two or more",
);
const HAS_PARTS: Phrase = Phrase::new(
    "сначала снимите с поля группы по годам, месяцам и другим частям даты",
    "remove the groups by years, months and other date parts from the field first",
);
const WRONG_STEP: Phrase = Phrase::new(
    "шаг должен быть больше нуля, а начало меньше конца",
    "the step must be positive and the start less than the end",
);
const TOO_MANY: Phrase = Phrase::new(
    "диапазонов получилось слишком много, увеличьте шаг",
    "there are too many ranges, use a larger step",
);

/// Больше диапазонов сводная не показывает.
const MAX_RANGES: f64 = 10_000.0;
/// Погрешность деления на шаг.
const NEAR: f64 = 1e-9;

/// Как значения столбца складываются в группы.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum GroupBy {
    Date {
        part: DatePart,
        /// Первый и последний день, если их задали. Остальные даты попадают в
        /// крайние группы.
        bounds: Option<(f64, f64)>,
    },
    Numbers(NumberSteps),
    /// Группа каждого значения. Незнакомое значение остаётся само по себе.
    Items {
        groups: Vec<Value>,
        places: Vec<(Value, usize)>,
    },
}

/// Диапазоны одной ширины.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct NumberSteps {
    pub start: f64,
    pub end: f64,
    pub step: f64,
    /// Граница задана, а не взята по данным.
    pub keeps_start: bool,
    pub keeps_end: bool,
    /// В столбце только целые: «10-14», а не «10-15».
    pub is_whole: bool,
    /// Группы по несколько дней. Начало и конец — первый и последний день.
    pub is_date: bool,
}

impl NumberSteps {
    fn count(&self) -> f64 {
        ((self.limit() - self.start) / self.step - NEAR)
            .ceil()
            .max(1.0)
    }

    /// Последний день входит в группу целиком.
    fn limit(&self) -> f64 {
        match self.is_date {
            true => self.end + 1.0,
            false => self.end,
        }
    }

    /// Конец, который пишет Excel: без заданной границы это день после
    /// последнего.
    pub fn stop(&self) -> f64 {
        match self.keeps_end {
            true => self.end,
            false => self.limit(),
        }
    }

    /// Правый край последнего диапазона.
    fn edge(&self) -> f64 {
        self.start + self.count() * self.step
    }

    /// Последний диапазон кончается ровно на границе и включает её.
    fn is_exact(&self) -> bool {
        !self.is_date && (self.edge() - self.end).abs() < NEAR * self.step
    }

    fn of(&self, number: f64) -> Value {
        let number = match self.is_date {
            true => number.floor(),
            false => number,
        };
        if number < self.start {
            return Value::Blank;
        }
        if self.is_date && number > self.end {
            return Value::text(DatePart::LATE);
        }
        let count = self.count();
        let place = ((number - self.start) / self.step + NEAR).floor();
        if place < count {
            return Value::Number(self.start + place * self.step);
        }
        match self.is_exact() && number <= self.end {
            true => Value::Number(self.start + (count - 1.0) * self.step),
            false => Value::text(DatePart::LATE),
        }
    }

    fn label(&self, low: f64, language: Language, date_1904: bool) -> String {
        let high = low + self.step;
        if self.is_date {
            let day = |serial| day(serial, language, date_1904);
            return format!("{} - {}", day(low), day(high - 1.0));
        }
        let is_last = (high - self.edge()).abs() < NEAR * self.step;
        let high = match self.is_whole {
            true if !(is_last && self.is_exact()) => high - 1.0,
            _ => high,
        };
        format!("{}-{}", plain(low, language), plain(high, language))
    }

    fn check(&self) -> Result<(), EditError> {
        let is_right = self.step > 0.0
            && [self.start, self.end, self.step]
                .iter()
                .all(|own| own.is_finite())
            && self.start <= self.end;
        if !is_right {
            return Err(EditError::Rule(WRONG_STEP));
        }
        if self.is_date && (self.step < 2.0 || self.step.fract() != 0.0) {
            return Err(EditError::Rule(WRONG_DAYS));
        }
        match self.count() > MAX_RANGES {
            true => Err(EditError::Rule(TOO_MANY)),
            false => Ok(()),
        }
    }

    /// Берёт незаданные границы из столбца.
    fn fit(&mut self, values: &[Value]) {
        let is_date = self.is_date;
        let whole = |own: f64| if is_date { own.floor() } else { own };
        let numbers = values.iter().filter_map(number).map(whole);
        let first = numbers.clone().fold(f64::INFINITY, f64::min);
        let last = numbers.clone().fold(f64::NEG_INFINITY, f64::max);
        if first.is_finite() && !self.keeps_start {
            self.start = first;
        }
        if last.is_finite() && !self.keeps_end {
            self.end = last;
        }
        let mut all = numbers.chain([self.start, self.step]);
        self.is_whole = all.all(|own| own.fract() == 0.0);
    }
}

fn number(value: &Value) -> Option<f64> {
    match value {
        Value::Number(number) => Some(*number),
        _ => None,
    }
}

/// Дата в подписи группы.
fn day(serial: f64, language: Language, date_1904: bool) -> String {
    let code = language.pick("dd.mm.yyyy", "m/d/yyyy");
    let value = Value::Number(serial);
    NumberFormat::new(code)
        .render(&value, language, date_1904)
        .text
}

fn plain(number: f64, language: Language) -> String {
    // Сложение шагов оставляет хвост в последних знаках.
    let value = Value::Number(ro_calc::numeric::round15(number));
    ro_calc::coerce::to_text(&value, language).map_or_else(|_| String::new(), |own| own.to_string())
}

impl PivotGroup {
    pub fn date(base: &str, part: DatePart) -> Self {
        Self {
            base: base.to_owned(),
            by: GroupBy::Date { part, bounds: None },
        }
    }

    /// Складывает ли группа по несколько дней.
    pub fn is_days(&self) -> bool {
        matches!(self.by, GroupBy::Numbers(steps) if steps.is_date)
    }

    /// Часть даты, если группа по датам.
    pub fn part(&self) -> Option<DatePart> {
        match self.by {
            GroupBy::Date { part, .. } => Some(part),
            _ => None,
        }
    }

    /// Группы значений столбца по порядку.
    pub fn values(&self, values: &[Value], date_1904: bool) -> Vec<Value> {
        let values = values.iter();
        match &self.by {
            GroupBy::Date { part, bounds } => values
                .map(|own| match (bounds, own) {
                    (Some((first, _)), Value::Number(day)) if day < first => Value::Blank,
                    (Some((_, last)), Value::Number(day)) if day.floor() > *last => {
                        Value::text(DatePart::LATE)
                    }
                    _ => part.of(own, date_1904),
                })
                .collect(),
            GroupBy::Numbers(steps) => values
                .map(|own| number(own).map_or(Value::Blank, |own| steps.of(own)))
                .collect(),
            GroupBy::Items { groups, places } => {
                let places: HashMap<Key, usize> = places
                    .iter()
                    .map(|(value, place)| (Key::new(value), *place))
                    .collect();
                values
                    .map(|own| {
                        let place = places.get(&Key::new(own));
                        let group = place.and_then(|place| groups.get(*place));
                        group.unwrap_or(own).clone()
                    })
                    .collect()
            }
        }
    }

    /// Все группы столбца по порядку. Первой идёт группа пустых и слишком малых
    /// значений, последней — слишком больших: так их перечисляет Excel.
    pub fn domain(&self, values: &[Value], date_1904: bool) -> Vec<Value> {
        match &self.by {
            GroupBy::Date { part, bounds } => {
                let edges = bounds.map(|(first, last)| [first, last].map(Value::Number));
                let source = edges.as_ref().map_or(values, |own| own.as_slice());
                part.domain(source, date_1904)
            }
            GroupBy::Numbers(steps) => {
                let ranges = (0..steps.count().min(MAX_RANGES) as u32)
                    .map(|at| Value::Number(steps.start + f64::from(at) * steps.step));
                std::iter::once(Value::Blank)
                    .chain(ranges)
                    .chain([Value::text(DatePart::LATE)])
                    .collect()
            }
            GroupBy::Items { groups, .. } => {
                let mut output = groups.clone();
                let mut known: std::collections::HashSet<Key> =
                    groups.iter().map(Key::new).collect();
                for own in self.values(values, date_1904) {
                    if known.insert(Key::new(&own)) {
                        output.push(own);
                    }
                }
                output
            }
        }
    }

    /// Подпись группы. `None` — подпись у неё такая же, как у обычного значения.
    pub fn label(&self, value: &Value, language: Language, date_1904: bool) -> Option<String> {
        let is_late = matches!(value, Value::Text(text) if &**text == DatePart::LATE);
        match &self.by {
            GroupBy::Date { part, bounds } => {
                let day = |serial: f64| day(serial, language, date_1904);
                match (value, bounds) {
                    (Value::Number(number), _) => Some(part.label(*number, language)),
                    (Value::Blank, Some((first, _))) => Some(format!("<{}", day(*first))),
                    (_, Some((_, last))) if is_late => Some(format!(">{}", day(*last))),
                    _ => None,
                }
            }
            GroupBy::Numbers(steps) => match value {
                Value::Number(low) => Some(steps.label(*low, language, date_1904)),
                Value::Blank if steps.is_date => {
                    let first = || day(steps.start, language, date_1904);
                    steps.keeps_start.then(|| format!("<{}", first()))
                }
                _ if steps.is_date => {
                    let last = || day(steps.stop(), language, date_1904);
                    is_late.then(|| format!(">{}", last()))
                }
                Value::Blank if steps.keeps_start => {
                    let first = plain(steps.start, language);
                    Some(tr!(language, "<{first} или (пусто)", "<{first} or (blank)"))
                }
                _ if is_late => {
                    let last = match steps.is_exact() {
                        true => steps.end,
                        false => steps.edge(),
                    };
                    Some(format!(">{}", plain(last, language)))
                }
                _ => None,
            },
            GroupBy::Items { .. } => None,
        }
    }
}

impl PivotTable {
    /// Незаданные границы диапазонов следуют за данными.
    pub(super) fn fit_groups(&mut self, records: &PivotRecords) {
        for field in &mut self.fields {
            let Some(PivotGroup {
                base,
                by: GroupBy::Numbers(steps),
            }) = &mut field.group
            else {
                continue;
            };
            let wanted = base.to_lowercase();
            let mut names = records.names.iter();
            if let Some(at) = names.position(|own| own.to_lowercase() == wanted) {
                steps.fit(&records.columns[at]);
            }
        }
    }

    /// Складывает числа столбца в диапазоны, а даты — в группы по несколько
    /// дней. Без шага они снимаются.
    pub(super) fn split(
        &mut self,
        field: usize,
        records: Option<&PivotRecords>,
        steps: Option<(Option<f64>, Option<f64>, f64)>,
    ) -> Result<(), EditError> {
        let own = &self.fields[field];
        let is_other = match &own.group {
            None => own.formula.is_some() || own.is_measure,
            Some(group) => !matches!(group.by, GroupBy::Numbers(_)),
        };
        if is_other {
            return Err(EditError::Rule(NOT_NUMBERS));
        }
        if own.is_date && !self.parts_of(field).is_empty() {
            return Err(EditError::Rule(HAS_PARTS));
        }
        let is_days = own.group.as_ref().is_some_and(PivotGroup::is_days);
        let is_date = own.is_date || is_days;
        let name = own.name.clone();
        let Some((start, end, step)) = steps else {
            self.fields[field].group = None;
            self.fields[field].items.clear();
            return Ok(());
        };
        let known = records.and_then(|records| {
            let wanted = name.to_lowercase();
            let mut names = records.names.iter();
            let at = names.position(|own| own.to_lowercase() == wanted)?;
            records.columns.get(at)
        });
        let values = known.map_or(&[][..], Vec::as_slice);
        if !values.is_empty() && !values.iter().any(|own| number(own).is_some()) {
            return Err(EditError::Rule(NOT_NUMBERS));
        }
        let mut steps = NumberSteps {
            start: start.unwrap_or(0.0),
            end: end.unwrap_or(0.0),
            step,
            keeps_start: start.is_some(),
            keeps_end: end.is_some(),
            is_whole: false,
            is_date,
        };
        steps.fit(values);
        steps.check()?;
        let own: &mut PivotField = &mut self.fields[field];
        own.group = Some(PivotGroup {
            base: name,
            by: GroupBy::Numbers(steps),
        });
        own.items.clear();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn steps(start: f64, end: f64, step: f64, is_whole: bool) -> PivotGroup {
        PivotGroup {
            base: "A".to_owned(),
            by: GroupBy::Numbers(NumberSteps {
                start,
                end,
                step,
                keeps_start: true,
                keeps_end: true,
                is_whole,
                is_date: false,
            }),
        }
    }

    fn labels(group: &PivotGroup) -> Vec<String> {
        let all = group.domain(&[], false).into_iter();
        all.map(|own| group.label(&own, Language::English, false).unwrap())
            .collect()
    }

    /// Подписи взяты из книг, которые сохранил Excel.
    #[test]
    fn ranges_are_named_like_in_excel() {
        let ages = labels(&steps(10.0, 90.0, 5.0, true));
        assert_eq!(ages.len(), 18);
        assert_eq!(ages[..3], ["<10 or (blank)", "10-14", "15-19"]);
        assert_eq!(ages[15..], ["80-84", "85-90", ">90"]);
        let sums = labels(&steps(32_674.0, 107_286.0, 15_000.0, true));
        assert_eq!(sums[1], "32674-47673");
        assert_eq!(sums[5..], ["92674-107673", ">107674"]);
    }

    #[test]
    fn numbers_fall_into_their_ranges() {
        let of = |group: &PivotGroup, number: f64| {
            let found = group.values(&[Value::Number(number)], false).remove(0);
            group.label(&found, Language::English, false).unwrap()
        };
        let whole = steps(10.0, 90.0, 5.0, true);
        for (number, wanted) in [
            (9.0, "<10 or (blank)"),
            (10.0, "10-14"),
            (85.0, "85-90"),
            (90.0, "85-90"),
            (91.0, ">90"),
        ] {
            assert_eq!(of(&whole, number), wanted);
        }
        let parts = steps(0.0, 1.0, 0.1, false);
        assert_eq!(of(&parts, 0.3), "0.3-0.4");
        assert_eq!(of(&parts, 0.29), "0.2-0.3");
    }

    #[test]
    fn days_are_put_into_weeks() {
        // С 5 по 20 января 2026 года по семь дней.
        let week = |keeps_end| PivotGroup {
            base: "A".to_owned(),
            by: GroupBy::Numbers(NumberSteps {
                start: 46_027.0,
                end: 46_042.0,
                step: 7.0,
                keeps_start: true,
                keeps_end,
                is_whole: true,
                is_date: true,
            }),
        };
        let wanted = [
            "<1/5/2026",
            "1/5/2026 - 1/11/2026",
            "1/12/2026 - 1/18/2026",
            "1/19/2026 - 1/25/2026",
        ];
        let own = labels(&week(true));
        assert_eq!(own[..4], wanted);
        assert_eq!(own[4], ">1/20/2026");
        // Без заданного конца Excel пишет день после последнего.
        assert_eq!(labels(&week(false))[4], ">1/21/2026");
        let of = |day: f64| week(true).values(&[Value::Number(day)], false).remove(0);
        assert_eq!(of(46_026.9), Value::Blank);
        assert_eq!(of(46_033.9), Value::Number(46_027.0));
        assert_eq!(of(46_034.0), Value::Number(46_034.0));
        assert_eq!(of(46_042.5), Value::Number(46_041.0));
        assert_eq!(of(46_043.0), Value::text(DatePart::LATE));
    }

    #[test]
    fn days_and_time_are_named() {
        let named = |part: DatePart, language: Language| {
            let group = PivotGroup::date("A", part);
            let all = group.domain(&[], false).into_iter();
            all.filter_map(|own| group.label(&own, language, false))
                .collect::<Vec<_>>()
        };
        let days = named(DatePart::Days, Language::English);
        assert_eq!(days.len(), 366);
        assert_eq!(
            (&*days[0], &*days[59], &*days[60]),
            ("1-Jan", "29-Feb", "1-Mar")
        );
        assert_eq!(days[365], "31-Dec");
        assert_eq!(named(DatePart::Days, Language::Russian)[0], "01.янв");
        let hours = named(DatePart::Hours, Language::English);
        assert_eq!(
            (&*hours[0], &*hours[12], &*hours[23]),
            ("12 AM", "12 PM", "11 PM")
        );
        assert_eq!(named(DatePart::Hours, Language::Russian)[7], "07");
        assert_eq!(named(DatePart::Seconds, Language::Russian)[59], ":59");
    }

    #[test]
    fn a_moment_falls_into_its_parts() {
        // 1 марта 2026 года, 13:45:30. В обычном году номер дня тот же.
        let serial = 46_082.0 + (13.0 * 3600.0 + 45.0 * 60.0 + 30.0) / 86_400.0;
        for (part, wanted) in [
            (DatePart::Days, 61.0),
            (DatePart::Hours, 13.0),
            (DatePart::Minutes, 45.0),
            (DatePart::Seconds, 30.0),
        ] {
            let group = PivotGroup::date("A", part);
            let found = group.values(&[Value::Number(serial)], false);
            assert_eq!(found, [Value::Number(wanted)], "{}", part.name());
        }
    }

    #[test]
    fn chosen_values_share_a_group() {
        let group = PivotGroup {
            base: "A".to_owned(),
            by: GroupBy::Items {
                groups: vec![Value::text("Юг"), Value::Number(3.0)],
                places: vec![
                    (Value::Number(1.0), 0),
                    (Value::Number(2.0), 0),
                    (Value::Number(3.0), 1),
                ],
            },
        };
        let source = [1.0, 3.0, 2.0, 7.0].map(Value::Number);
        let found = group.values(&source, false);
        assert_eq!(found[0], Value::text("Юг"));
        assert_eq!(found[2], Value::text("Юг"));
        // Новое значение остаётся само по себе и встаёт в конец.
        assert_eq!(found[3], Value::Number(7.0));
        assert_eq!(group.domain(&source, false).len(), 3);
    }
}
