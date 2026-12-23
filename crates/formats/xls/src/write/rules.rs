//! Условное форматирование. Простые правила понимает и Excel 97, остальные
//! записываются так, как их хранит Excel 2007.

use ro_calc::{Cell, Range};
use ro_codecs::bytes::Put;
use ro_ptg::Kind;
use ro_sheets::{
    Bound, BoundKind, Comparison, Condition, ConditionalRule, IconSet, Period, TextMatch,
};

use super::colors::{Colors, precise};
use super::loss::{Loss, Losses};
use super::names::Links;
use super::prepare::clipped;
use super::stream::Stream;
use super::{format, ranges};
use crate::ids;

/// Столько правил Excel 97 проверяет у одной ячейки.
const MAX_OLD: usize = 3;

/// Правило, готовое к записи.
struct Ready {
    kind: u8,
    operator: u8,
    template: u16,
    formulas: [Vec<u8>; 2],
    parameters: [u8; 16],
    /// Шкала, полоса, значки или отбор первых значений.
    own: Vec<u8>,
    format: format::Format,
    stops: bool,
    priority: u16,
}

/// Правила одной области.
struct Group {
    ranges: Vec<Range>,
    is_old: bool,
    rules: Vec<Ready>,
}

pub fn put(
    rules: &[ConditionalRule],
    (links, colors): (&mut Links, &mut Colors),
    losses: &mut Losses,
    output: &mut Stream,
) {
    let mut groups: Vec<Group> = Vec::new();
    for (index, rule) in rules.iter().enumerate() {
        let ranges = clipped(&rule.ranges);
        let known = !ranges.is_empty() && ranges.len() <= ranges::MAX_AREAS;
        let ready = known.then(|| ready(rule, links, colors, losses)).flatten();
        let Some(mut ready) = ready else {
            losses.add(Loss::Rule);
            continue;
        };
        ready.priority = index as u16 + 1;
        let touches = |own: &Group| {
            let mut all = own.ranges.iter();
            all.any(|own| ranges.iter().any(|range| own.intersection(range).is_some()))
        };
        let is_simple = matches!(ready.kind, 1 | 2);
        let same = groups
            .iter_mut()
            .find(|own| own.is_old && own.ranges == ranges);
        match same {
            Some(own) if is_simple && own.rules.len() < MAX_OLD => own.rules.push(ready),
            _ => {
                let is_taken = groups.iter().any(|own| own.is_old && touches(own));
                groups.push(Group {
                    ranges,
                    is_old: is_simple && !is_taken,
                    rules: vec![ready],
                });
            }
        }
    }
    for (index, group) in groups.iter().enumerate() {
        group.put(index as u16 + 1, output);
    }
    for (index, group) in groups.iter().enumerate().filter(|(_, own)| own.is_old) {
        group.extend(index as u16 + 1, output);
    }
}

/// Заголовок новой записи с областью, к которой она относится.
fn head(id: u16, area: Option<&Range>) -> Vec<u8> {
    let mut data = Vec::new();
    data.put_u16(id);
    data.put_u16(u16::from(area.is_some()));
    match area {
        Some(area) => ranges::put(area, &mut data),
        None => data.put(&[0; 8]),
    }
    data
}

impl Group {
    fn put(&self, id: u16, output: &mut Stream) {
        let bounds = ranges::bounds(&self.ranges);
        let mut data = match self.is_old {
            true => Vec::new(),
            false => head(ids::CONDITIONS12, Some(&bounds)),
        };
        data.put_u16(self.rules.len() as u16);
        data.put_u16(id << 1);
        ranges::put(&bounds, &mut data);
        ranges::put_all(&self.ranges, &mut data);
        if self.is_old {
            output.put(ids::CONDITIONS, &data);
            for rule in &self.rules {
                output.put(ids::CONDITION, &rule.old_record());
            }
        } else {
            output.put(ids::CONDITIONS12, &data);
            for rule in &self.rules {
                output.put(ids::CONDITION12, &rule.new_record());
            }
        }
    }

    /// Порядок, остановка и точные цвета старых правил.
    fn extend(&self, id: u16, output: &mut Stream) {
        let bounds = ranges::bounds(&self.ranges);
        for (index, rule) in self.rules.iter().enumerate() {
            let mut data = head(ids::CONDITION_EXT, Some(&bounds));
            data.put_u32(0);
            data.put_u16(id);
            data.put_u16(index as u16);
            data.put(&[rule.operator, rule.template as u8]);
            data.put_u16(rule.priority);
            let has_format = rule.format.has_exact();
            data.put(&[1 | u8::from(rule.stops) << 1, u8::from(has_format)]);
            if has_format {
                rule.format.put_whole(&mut data);
            }
            data.put_u8(16);
            data.put(&rule.parameters);
            output.put(ids::CONDITION_EXT, &data);
        }
    }
}

impl Ready {
    fn old_record(&self) -> Vec<u8> {
        let mut data = vec![self.kind, self.operator];
        data.put_u16(self.formulas[0].len() as u16);
        data.put_u16(self.formulas[1].len() as u16);
        data.put(&self.format.data);
        data.put(&self.formulas.concat());
        data
    }

    fn new_record(&self) -> Vec<u8> {
        let mut data = head(ids::CONDITION12, None);
        data.put(&[self.kind, self.operator]);
        data.put_u16(self.formulas[0].len() as u16);
        data.put_u16(self.formulas[1].len() as u16);
        if matches!(self.kind, 3 | 4 | 6) {
            data.put(&[0; 6]);
        } else {
            self.format.put_whole(&mut data);
        }
        data.put(&self.formulas.concat());
        // Дополнительного условия у правила нет.
        data.put_u16(0);
        data.put_u8(u8::from(self.stops) << 1);
        data.put_u16(self.priority);
        data.put_u16(self.template);
        data.put_u8(16);
        data.put(&self.parameters);
        data.put(&self.own);
        data
    }
}

fn sign(comparison: Comparison) -> u8 {
    match comparison {
        Comparison::Between => 1,
        Comparison::NotBetween => 2,
        Comparison::Equal => 3,
        Comparison::NotEqual => 4,
        Comparison::Greater => 5,
        Comparison::Less => 6,
        Comparison::GreaterOrEqual => 7,
        Comparison::LessOrEqual => 8,
    }
}

/// Образец правила про дату и его номер в параметрах.
fn period(own: Period) -> (u16, u8) {
    match own {
        Period::Today => (15, 0),
        Period::Tomorrow => (16, 6),
        Period::Yesterday => (17, 1),
        Period::LastSevenDays => (18, 2),
        Period::LastMonth => (19, 5),
        Period::NextMonth => (20, 8),
        Period::ThisWeek => (21, 3),
        Period::NextWeek => (22, 7),
        Period::LastWeek => (23, 4),
        Period::ThisMonth => (24, 9),
    }
}

/// Области правила постоянными адресами через запятую.
fn absolute(ranges: &[Range]) -> String {
    let cell = |cell: Cell| format!("${}${}", ro_calc::column_name(cell.column), cell.row + 1);
    let all = ranges
        .iter()
        .map(|range| format!("{}:{}", cell(range.start), cell(range.end)));
    all.collect::<Vec<_>>().join(",")
}

/// Формула для условий, которые сравнивают ячейку с остальными. Excel 97
/// считает по ней, новый узнаёт само правило по образцу.
fn compared(condition: &Condition, ranges: &[Range], corner: Cell) -> Option<String> {
    let all = absolute(ranges);
    Some(match condition {
        Condition::Repeated { is_unique } => {
            let counts = all.split(',').map(|own| format!("COUNTIF({own},{corner})"));
            let counts = counts.collect::<Vec<_>>().join("+");
            let sign = if *is_unique { "=1" } else { ">1" };
            format!("AND({counts}{sign},NOT(ISBLANK({corner})))")
        }
        Condition::Average {
            is_below,
            includes_equal,
            deviations,
        } => {
            let sign = if *is_below { "<" } else { ">" };
            let equal = if *includes_equal { "=" } else { "" };
            let shift = match (deviations, is_below) {
                (0, _) => String::new(),
                (count, true) => format!("-{count}*STDEVP({all})"),
                (count, false) => format!("+{count}*STDEVP({all})"),
            };
            format!("{corner}{sign}{equal}AVERAGE({all}){shift}")
        }
        other => other.file_formula(corner)?,
    })
}

fn ready(
    rule: &ConditionalRule,
    links: &mut Links,
    colors: &mut Colors,
    losses: &mut Losses,
) -> Option<Ready> {
    let base = rule.corner();
    let mut formula = |text: &str| ranges::formula(text, Kind::Rule, base, links);
    let mut formulas = [Vec::new(), Vec::new()];
    let mut parameters = [0; 16];
    let mut own = Vec::new();
    let mut operator = 0;
    let (kind, template) = match &rule.condition {
        Condition::Compare {
            comparison,
            first,
            second,
        } => {
            operator = sign(*comparison);
            formulas[0] = formula(first)?;
            if let Some(second) = second.as_ref().filter(|_| comparison.is_pair()) {
                formulas[1] = formula(second)?;
            }
            (1, 0)
        }
        Condition::Top {
            count,
            is_percent,
            is_bottom,
        } => {
            let flags = u8::from(!is_bottom) | u8::from(*is_percent) << 1;
            let limit = if *is_percent { 100 } else { 1000 };
            let count = (*count).clamp(1, limit) as u16;
            own.put_u16(4);
            own.put(&[0, flags]);
            own.put_u16(count);
            parameters[0] = flags;
            parameters[1..3].copy_from_slice(&count.to_le_bytes());
            (5, 5)
        }
        Condition::Scale(stops) => {
            let last = stops.len().checked_sub(1).filter(|last| *last > 0)?;
            own.put(&[0, 0, 0, stops.len() as u8, stops.len() as u8, 3]);
            let share = |index: usize| index as f64 / last as f64;
            for (index, stop) in stops.iter().enumerate() {
                bound(&stop.bound, index == last, &mut formula, &mut own)?;
                own.put_f64(share(index));
            }
            for (index, stop) in stops.iter().enumerate() {
                own.put_f64(share(index));
                precise(stop.color, &mut own);
            }
            (3, 2)
        }
        Condition::Bar(bar) => {
            if bar.negative.is_some() || bar.is_solid {
                losses.add(Loss::Bar);
            }
            let least = bar.lengths.0.min(99) as u8;
            let most = (bar.lengths.1.min(100) as u8).max(least + 1);
            own.put(&[0, 0, 0, u8::from(!bar.hides_value) << 1, least, most]);
            precise(bar.color, &mut own);
            bound(&bar.low, false, &mut formula, &mut own)?;
            bound(&bar.high, true, &mut formula, &mut own)?;
            (4, 3)
        }
        Condition::Icons(icons) => {
            let set = IconSet::ALL.iter().position(|set| *set == icons.set)?;
            let flags = u8::from(icons.hides_value) | u8::from(icons.is_reversed) << 2;
            own.put(&[0, 0, 0, icons.bounds.len() as u8, set as u8, flags]);
            for (value, includes) in &icons.bounds {
                bound(value, false, &mut formula, &mut own)?;
                own.put_u8(u8::from(*includes));
                own.put(&[0; 4]);
            }
            (6, 4)
        }
        Condition::Foreign(_) => return None,
        other => {
            formulas[0] = formula(&compared(other, &rule.ranges, base)?)?;
            let template = match other {
                Condition::Text { kind, .. } => {
                    parameters[0] = match kind {
                        TextMatch::Contains => 0,
                        TextMatch::Lacks => 1,
                        TextMatch::Begins => 2,
                        TextMatch::Ends => 3,
                    };
                    8
                }
                Condition::Blank(true) => 9,
                Condition::Blank(false) => 10,
                Condition::Error(true) => 11,
                Condition::Error(false) => 12,
                Condition::Repeated { is_unique } => {
                    if *is_unique {
                        7
                    } else {
                        27
                    }
                }
                Condition::Period(own) => {
                    let (template, number) = period(*own);
                    parameters[0] = number;
                    template
                }
                Condition::Average {
                    is_below,
                    includes_equal,
                    deviations,
                } => {
                    parameters[0] = (*deviations).min(3) as u8;
                    match (is_below, includes_equal) {
                        (false, false) => 25,
                        (true, false) => 26,
                        (false, true) => 29,
                        (true, true) => 30,
                    }
                }
                _ => 1,
            };
            (2, template)
        }
    };
    Some(Ready {
        kind,
        operator,
        template,
        formulas,
        parameters,
        own,
        format: format::encode(&rule.format, colors),
        stops: rule.stops && !matches!(kind, 3 | 4 | 6),
        priority: 0,
    })
}

/// Граница шкалы: вид, формула и число, если формулы нет.
fn bound(
    own: &Bound,
    is_last: bool,
    formula: &mut impl FnMut(&str) -> Option<Vec<u8>>,
    output: &mut Vec<u8>,
) -> Option<()> {
    let kind = match own.kind {
        BoundKind::Number => 1,
        BoundKind::Automatic if is_last => 3,
        BoundKind::Automatic | BoundKind::Least => 2,
        BoundKind::Greatest => 3,
        BoundKind::Percent => 4,
        BoundKind::Percentile => 5,
        BoundKind::Formula => 7,
    };
    output.put_u8(kind);
    if !own.has_value() {
        output.put_u16(0);
        return Some(());
    }
    let number = own.value.trim().parse::<f64>().ok();
    if let Some(number) = number.filter(|_| kind != 7) {
        output.put_u16(0);
        output.put_f64(number);
        return Some(());
    }
    let tokens = formula(&own.value)?;
    output.put_u16(tokens.len() as u16);
    output.put(&tokens);
    Some(())
}
