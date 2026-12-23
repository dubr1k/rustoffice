//! Какие правила сработали в ячейках и как они выглядят.

use std::collections::HashMap;
use std::sync::Arc;

use ro_calc::syntax::{Expr, wrap_references};
use ro_calc::{Cell, CellKey, Range, SheetId, Value};

use super::{
    BarLook, Bound, BoundKind, Condition, ConditionalRule, DataBar, IconLook, IconRule, Look,
    RuleFormat, ScaleStop,
};
use crate::Workbook;
use crate::references::parse;

type Calculate<'a> = &'a dyn Fn(&Expr, CellKey) -> Value;

/// Правила листа, подготовленные к проверке ячеек. Средние, пороги и повторы
/// посчитаны заранее. После любой правки книги их готовят заново.
pub struct Highlights {
    sheet: SheetId,
    rules: Vec<Prepared>,
}

struct Prepared {
    ranges: Vec<Range>,
    corner: Cell,
    test: Test,
    format: RuleFormat,
    stops: bool,
}

enum Test {
    Formula(Arc<Expr>),
    Repeated {
        counts: HashMap<Content, u32>,
        is_unique: bool,
    },
    /// Подходят числа не меньше или не больше порога.
    Limit {
        limit: f64,
        is_below: bool,
        includes_equal: bool,
    },
    Scale(Vec<(f64, [u8; 3])>),
    Bar {
        low: f64,
        high: f64,
        bar: DataBar,
    },
    Icons {
        limits: Vec<(f64, bool)>,
        rule: IconRule,
    },
}

/// Содержимое ячейки для поиска повторов. Регистр букв не важен.
#[derive(PartialEq, Eq, Hash)]
enum Content {
    Number(u64),
    Text(String),
    Bool(bool),
}

impl Content {
    fn of(value: &Value) -> Option<Self> {
        match value {
            // Ноль бывает с двумя знаками, а равен одному и тому же.
            Value::Number(number) => Some(Self::Number((number + 0.0).to_bits())),
            Value::Text(text) if !text.is_empty() => Some(Self::Text(text.to_lowercase())),
            Value::Bool(flag) => Some(Self::Bool(*flag)),
            _ => None,
        }
    }
}

fn is_true(value: &Value) -> bool {
    match value {
        Value::Number(number) => *number != 0.0,
        Value::Bool(flag) => *flag,
        Value::Array(array) => !array.is_empty() && is_true(array.get(0, 0)),
        _ => false,
    }
}

impl Highlights {
    pub fn new(book: &Workbook, sheet: SheetId) -> Self {
        let rules = book.rules(sheet);
        let known: Vec<&ConditionalRule> = rules.iter().filter(|rule| !rule.is_foreign()).collect();
        if known.is_empty() {
            let rules = Vec::new();
            return Self { sheet, rules };
        }
        let rules = book.book.calculate_each(|calculate| {
            let prepared = known.iter().filter_map(|rule| {
                let corner = rule.corner();
                Some(Prepared {
                    test: prepare(book, sheet, rule, calculate)?,
                    ranges: rule.ranges.clone(),
                    corner,
                    format: rule.format.clone(),
                    stops: rule.stops,
                })
            });
            prepared.collect()
        });
        Self { sheet, rules }
    }

    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }

    /// Есть ли у ячейки хотя бы одно правило.
    pub fn covers(&self, cell: Cell) -> bool {
        let mut rules = self.rules.iter();
        rules.any(|rule| rule.contains(cell))
    }

    /// Вид ячеек в том же порядке. Их выгоднее спрашивать сразу много.
    pub fn looks(&self, book: &Workbook, cells: &[Cell]) -> Vec<Look> {
        if self.is_empty() || cells.is_empty() {
            return vec![Look::default(); cells.len()];
        }
        book.book.calculate_each(|calculate| {
            let looks = cells.iter().map(|cell| self.look(book, *cell, calculate));
            looks.collect()
        })
    }

    fn look(&self, book: &Workbook, cell: Cell, calculate: Calculate<'_>) -> Look {
        let key = CellKey::new(self.sheet, cell);
        let value = book.book.value(key);
        let mut look = Look::default();
        for rule in self.rules.iter().filter(|rule| rule.contains(cell)) {
            if rule.apply(key, &value, calculate, &mut look) && rule.stops {
                break;
            }
        }
        look
    }
}

impl Prepared {
    fn contains(&self, cell: Cell) -> bool {
        self.ranges.iter().any(|range| range.contains(cell))
    }

    /// Накладывает правило. `true` означает, что оно сработало.
    fn apply(
        &self,
        key: CellKey,
        value: &Value,
        calculate: Calculate<'_>,
        look: &mut Look,
    ) -> bool {
        let number = match value {
            Value::Number(number) => Some(*number),
            _ => None,
        };
        let is_met = match &self.test {
            Test::Formula(expr) => {
                let rows = i64::from(key.cell.row) - i64::from(self.corner.row);
                let columns = i64::from(key.cell.column) - i64::from(self.corner.column);
                let expr = wrap_references((**expr).clone(), rows, columns);
                is_true(&calculate(&expr, key))
            }
            Test::Repeated { counts, is_unique } => {
                let count = Content::of(value).and_then(|content| counts.get(&content));
                count.is_some_and(|count| (*count == 1) == *is_unique)
            }
            Test::Limit {
                limit,
                is_below,
                includes_equal,
            } => number.is_some_and(|number| match (is_below, includes_equal) {
                (true, true) => number <= *limit,
                (true, false) => number < *limit,
                (false, true) => number >= *limit,
                (false, false) => number > *limit,
            }),
            Test::Scale(stops) => {
                let Some(number) = number else { return false };
                let format = RuleFormat {
                    fill: Some(blend(stops, number)),
                    ..RuleFormat::default()
                };
                look.add(&format);
                return true;
            }
            Test::Bar { low, high, bar } => {
                let Some(number) = number else { return false };
                if look.bar.is_none() {
                    look.bar = Some(bar_look(*low, *high, bar, number));
                    look.hides_value |= bar.hides_value;
                }
                return true;
            }
            Test::Icons { limits, rule } => {
                let Some(number) = number else { return false };
                if look.icon.is_none() {
                    let reached = limits.iter().rposition(|(limit, includes)| match includes {
                        true => number >= *limit,
                        false => number > *limit,
                    });
                    let index = reached.unwrap_or(0);
                    let index = match rule.is_reversed {
                        true => limits.len() - 1 - index,
                        false => index,
                    };
                    let set = rule.set;
                    look.icon = Some(IconLook { set, index });
                    look.hides_value |= rule.hides_value;
                }
                return true;
            }
        };
        if is_met {
            look.add(&self.format);
        }
        is_met
    }
}

fn prepare(
    book: &Workbook,
    sheet: SheetId,
    rule: &ConditionalRule,
    calculate: Calculate<'_>,
) -> Option<Test> {
    let corner = rule.corner();
    if let Some(text) = rule.condition.test(corner) {
        return parse(&text).map(|expr| Test::Formula(Arc::new(expr)));
    }
    let data = book.book.sheet(sheet)?;
    let inside = data.values().filter(|(cell, _)| rule.contains(*cell));
    if let Condition::Repeated { is_unique } = rule.condition {
        let mut counts = HashMap::new();
        for content in inside.filter_map(|(_, value)| Content::of(value)) {
            *counts.entry(content).or_insert(0) += 1;
        }
        return Some(Test::Repeated { counts, is_unique });
    }
    let mut numbers: Vec<f64> = inside
        .filter_map(|(_, value)| match value {
            Value::Number(number) => Some(*number),
            _ => None,
        })
        .collect();
    numbers.sort_unstable_by(f64::total_cmp);
    let (least, greatest) = (*numbers.first()?, *numbers.last()?);
    let place = |bound: &Bound, is_high: bool| {
        let own = || {
            let expr = parse(&bound.value)?;
            match calculate(&expr, CellKey::new(sheet, corner)) {
                Value::Number(number) => Some(number),
                _ => None,
            }
        };
        Some(match bound.kind {
            BoundKind::Automatic if is_high => greatest.max(0.0),
            BoundKind::Automatic => least.min(0.0),
            BoundKind::Least => least,
            BoundKind::Greatest => greatest,
            BoundKind::Number | BoundKind::Formula => own()?,
            BoundKind::Percent => least + (greatest - least) * own()? / 100.0,
            BoundKind::Percentile => percentile(&numbers, own()? / 100.0),
        })
    };
    Some(match &rule.condition {
        Condition::Top {
            count,
            is_percent,
            is_bottom,
        } => {
            let total = numbers.len();
            let count = *count as usize;
            let count = match is_percent {
                true => total * count.min(100) / 100,
                false => count,
            };
            let count = count.clamp(1, total);
            Test::Limit {
                limit: match is_bottom {
                    true => numbers[count - 1],
                    false => numbers[total - count],
                },
                is_below: *is_bottom,
                includes_equal: true,
            }
        }
        Condition::Average {
            is_below,
            includes_equal,
            deviations,
        } => {
            let total = numbers.len() as f64;
            let average = numbers.iter().sum::<f64>() / total;
            let squares = numbers.iter().map(|number| (number - average).powi(2));
            let deviation = (squares.sum::<f64>() / total).sqrt() * f64::from(*deviations);
            Test::Limit {
                limit: match is_below {
                    true => average - deviation,
                    false => average + deviation,
                },
                is_below: *is_below,
                includes_equal: *includes_equal,
            }
        }
        Condition::Scale(stops) => {
            let last = stops.len().checked_sub(1)?;
            let places = stops.iter().enumerate().map(|(index, stop)| {
                let ScaleStop { bound, color } = stop;
                Some((place(bound, index == last)?, *color))
            });
            Test::Scale(places.collect::<Option<_>>()?)
        }
        Condition::Bar(bar) => Test::Bar {
            low: place(&bar.low, false)?,
            high: place(&bar.high, true)?,
            bar: bar.clone(),
        },
        Condition::Icons(rule) => {
            let limits = rule.bounds.iter().enumerate();
            let limits = limits.map(|(index, (bound, includes))| {
                // Первый значок достаётся всему, что ниже второй границы.
                let limit = match index {
                    0 => f64::NEG_INFINITY,
                    _ => place(bound, false)?,
                };
                Some((limit, *includes || index == 0))
            });
            Test::Icons {
                limits: limits.collect::<Option<_>>()?,
                rule: rule.clone(),
            }
        }
        _ => return None,
    })
}

/// Процентиль с линейной интерполяцией, как ПРОЦЕНТИЛЬ.ВКЛ.
fn percentile(sorted: &[f64], share: f64) -> f64 {
    let last = sorted.len().saturating_sub(1);
    let place = share.clamp(0.0, 1.0) * last as f64;
    let low = place.floor() as usize;
    let high = (low + 1).min(last);
    sorted[low] + (sorted[high] - sorted[low]) * place.fract()
}

/// Цвет числа на шкале.
fn blend(stops: &[(f64, [u8; 3])], number: f64) -> [u8; 3] {
    let Some((_, first)) = stops.first() else {
        return [255; 3];
    };
    let mut color = *first;
    for pair in stops.windows(2) {
        let [(low, from), (high, to)] = pair else {
            break;
        };
        if number < *low {
            break;
        }
        let share = match high > low {
            true => ((number - low) / (high - low)).min(1.0),
            false => 1.0,
        };
        color = std::array::from_fn(|index| {
            let (from, to) = (f64::from(from[index]), f64::from(to[index]));
            (from + (to - from) * share).round() as u8
        });
    }
    color
}

fn bar_look(low: f64, high: f64, bar: &DataBar, number: f64) -> BarLook {
    let size = high - low;
    let share = |value: f64| match size > 0.0 {
        true => ((value - low) / size).clamp(0.0, 1.0),
        false => 1.0,
    };
    let (shortest, longest) = (f64::from(bar.lengths.0), f64::from(bar.lengths.1));
    let (shortest, longest) = (shortest / 100.0, longest / 100.0);
    let axis = (low < 0.0 && size > 0.0).then(|| share(0.0));
    let (from, to) = match axis {
        Some(axis) => (axis.min(share(number)), axis.max(share(number))),
        None => (0.0, shortest + (longest - shortest) * share(number)),
    };
    let color = match bar.negative {
        Some(color) if number < 0.0 => color,
        _ => bar.color,
    };
    BarLook {
        from,
        to,
        axis,
        color,
        is_solid: bar.is_solid,
    }
}
