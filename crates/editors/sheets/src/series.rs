//! Продолжение ряда: по образцу из нескольких ячеек находит правило и
//! вычисляет остальные. Листа и оформления не знает.

mod dates;
pub(crate) mod labels;
mod numbers;

use ro_calc::Value;
use ro_i18n::Phrase;

use crate::EditError;
use labels::{Counter, Names};
use numbers::Progression;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DateUnit {
    Day,
    /// Дни с понедельника по пятницу.
    Weekday,
    Month,
    Year,
}

/// Как продолжить ряд.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SeriesKind {
    /// Как маркер заполнения в Excel: одно число копируется, даты, тексты с
    /// номером, месяцы и дни недели продолжаются, несколько чисел дают
    /// линейный ряд.
    Auto,
    /// Наоборот: одно число растёт на единицу, остальное копируется.
    Flip,
    Copy,
    /// Прибавляет шаг. Без шага он берётся из образца или равен единице.
    Linear(Option<f64>),
    /// Умножает на шаг. Без шага нужны хотя бы два числа.
    Growth(Option<f64>),
    Dates(DateUnit, i32),
}

/// Ячейка образца.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Seed {
    Number(f64),
    Date(f64),
    Text(String),
    /// Формула, пустая ячейка, логическое значение или ошибка.
    Other,
}

/// Что поставить в ячейку ряда.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Next {
    /// Копия ячейки образца с этим номером.
    Copy(usize),
    Value(Value),
}

enum Rule {
    Copy,
    Numbers(Progression),
    Dates(dates::Calendar),
    Counter(Counter),
    Names(Names),
}

/// Соседние ячейки образца с общим правилом.
struct Run {
    start: usize,
    count: usize,
    rule: Rule,
}

/// Ряд одной строки или одного столбца.
pub(crate) struct Lane {
    runs: Vec<Run>,
    period: usize,
}

impl Lane {
    /// `epoch` переводит число книги в дату системы 1900.
    pub fn new(seeds: &[Seed], kind: SeriesKind, epoch: f64) -> Result<Self, EditError> {
        let mut runs = Vec::new();
        let mut start = 0;
        while start < seeds.len() {
            let count = run_length(&seeds[start..]);
            let rule = rule(&seeds[start..start + count], kind, epoch)?;
            runs.push(Run { start, count, rule });
            start += count;
        }
        Ok(Self {
            runs,
            period: seeds.len(),
        })
    }

    /// Есть ли в образце то, к чему относится выбранный вид ряда.
    pub fn is_moving(&self) -> bool {
        self.runs.iter().any(|run| !matches!(run.rule, Rule::Copy))
    }

    /// Ячейка с номером `index` от начала образца. До него номера отрицательны.
    pub fn at(&self, index: i64) -> Result<Next, EditError> {
        let period = self.period.max(1) as i64;
        let place = index.rem_euclid(period) as usize;
        let inside = |run: &&Run| (run.start..run.start + run.count).contains(&place);
        let Some(run) = self.runs.iter().find(inside) else {
            return Ok(Next::Copy(place));
        };
        // Номер внутри своей группы: чужие ячейки между повторами не считаются.
        let order = index.div_euclid(period) * run.count as i64 + (place - run.start) as i64;
        let number = |value: Option<f64>| {
            let value = value.filter(|value| value.is_finite());
            value.map(Value::Number).ok_or_else(outside)
        };
        Ok(Next::Value(match &run.rule {
            Rule::Copy => return Ok(Next::Copy(place)),
            Rule::Numbers(numbers) => number(Some(numbers.at(order)))?,
            Rule::Dates(dates) => number(dates.at(order))?,
            Rule::Counter(counter) => Value::text(counter.at(order)),
            Rule::Names(names) => Value::text(names.at(order)),
        }))
    }
}

fn outside() -> EditError {
    EditError::Series(Phrase::new(
        "ряд выходит за допустимые числа или даты",
        "the series runs past the allowed numbers or dates",
    ))
}

/// Сколько первых ячеек продолжаются одним правилом.
fn run_length(seeds: &[Seed]) -> usize {
    let same = |test: &dyn Fn(&Seed) -> bool| seeds.iter().take_while(|seed| test(seed)).count();
    match &seeds[0] {
        Seed::Number(_) => same(&|seed| matches!(seed, Seed::Number(_))),
        Seed::Date(_) => same(&|seed| matches!(seed, Seed::Date(_))),
        Seed::Other => same(&|seed| matches!(seed, Seed::Other)),
        Seed::Text(_) => {
            let texts: Vec<&str> = seeds.iter().map_while(Seed::text).collect();
            labels::common_names(&texts)
                .max(labels::common_labels(&texts))
                .max(1)
        }
    }
}

impl Seed {
    fn text(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text),
            _ => None,
        }
    }

    fn number(&self) -> Option<f64> {
        match self {
            Self::Number(number) | Self::Date(number) => Some(*number),
            _ => None,
        }
    }
}

fn rule(seeds: &[Seed], kind: SeriesKind, epoch: f64) -> Result<Rule, EditError> {
    let is_single = seeds.len() == 1;
    if kind == SeriesKind::Copy {
        return Ok(Rule::Copy);
    }
    if let Some(numbers) = seeds.iter().map(Seed::number).collect::<Option<Vec<f64>>>() {
        let is_date = matches!(seeds[0], Seed::Date(_));
        return Ok(match kind {
            SeriesKind::Flip if is_single && !is_date => {
                Rule::Numbers(Progression::linear(&numbers, Some(1.0)))
            }
            SeriesKind::Copy | SeriesKind::Flip => Rule::Copy,
            SeriesKind::Linear(step) => {
                let step = step.or(is_single.then_some(1.0));
                Rule::Numbers(Progression::linear(&numbers, step))
            }
            SeriesKind::Growth(_) if is_date => Rule::Copy,
            SeriesKind::Growth(ratio) => Rule::Numbers(Progression::growth(&numbers, ratio)?),
            SeriesKind::Dates(unit, step) if is_date => {
                Rule::Dates(dates::Calendar::new(&numbers, unit, step, epoch))
            }
            SeriesKind::Auto if is_date => match dates::Calendar::guess(&numbers, epoch) {
                Some(calendar) => Rule::Dates(calendar),
                None => {
                    // Время идёт по часу, дата — по дню.
                    let step = if numbers[0] < 1.0 { 1.0 / 24.0 } else { 1.0 };
                    Rule::Numbers(Progression::linear(&numbers, is_single.then_some(step)))
                }
            },
            SeriesKind::Auto | SeriesKind::Dates(..) if is_single => Rule::Copy,
            SeriesKind::Auto | SeriesKind::Dates(..) => {
                Rule::Numbers(Progression::linear(&numbers, None))
            }
        });
    }
    let texts: Vec<&str> = seeds.iter().map_while(Seed::text).collect();
    if texts.len() < seeds.len() || kind == SeriesKind::Flip {
        return Ok(Rule::Copy);
    }
    let step = match kind {
        SeriesKind::Linear(Some(step)) if step.fract() == 0.0 => Some(step as i64),
        SeriesKind::Linear(None) | SeriesKind::Auto => None,
        _ => return Ok(Rule::Copy),
    };
    Ok(match Names::new(&texts, step) {
        Some(names) => Rule::Names(names),
        None => Counter::new(&texts, step).map_or(Rule::Copy, Rule::Counter),
    })
}
