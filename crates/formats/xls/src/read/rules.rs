//! Условное форматирование: правила Excel 97 и расширенные правила Excel 2007.

use ro_calc::{Cell, Range};
use ro_codecs::bytes::Bytes;
use ro_sheets::{
    Bound, BoundKind, Comparison, Condition, ConditionalRule, DataBar, IconRule, IconSet, Period,
    RuleFormat, ScaleStop,
};

use super::globals::Globals;
use super::{format, sheet};
use crate::ids;
use crate::lost::{Loss, Lost};
use crate::record::Record;

/// Правило и его место в порядке проверки.
struct Ranked {
    priority: u16,
    group: u16,
    /// Номер правила в своей группе.
    index: u16,
    rule: ConditionalRule,
}

pub(super) struct Rules<'a> {
    globals: &'a Globals,
    list: Vec<Ranked>,
    ranges: Vec<Range>,
    group: u16,
    count: u16,
}

/// Ячейка, от которой отсчитаны ссылки правил.
pub(crate) fn origin(ranges: &[Range]) -> Cell {
    let row = ranges.iter().map(|range| range.start.row).min();
    let column = ranges.iter().map(|range| range.start.column).min();
    Cell::new(row.unwrap_or(0), column.unwrap_or(0))
}

/// Части правила, общие для обеих записей.
struct Parts<'a> {
    kind: u8,
    operator: u8,
    template: u16,
    formulas: [&'a [u8]; 2],
    parameters: [u8; 16],
}

impl<'a> Rules<'a> {
    pub fn new(globals: &'a Globals) -> Self {
        Self {
            globals,
            list: Vec::new(),
            ranges: Vec::new(),
            group: 0,
            count: 0,
        }
    }

    pub fn record(&mut self, record: &Record, lost: &mut Lost) -> bool {
        let mut input = record.input();
        let known = match record.id {
            ids::CONDITIONS => self.start(input),
            ids::CONDITIONS12 => input.skip(12).and_then(|()| self.start(input)),
            ids::CONDITION => self.old(input),
            ids::CONDITION12 => self.new_rule(input),
            ids::CONDITION_EXT => self.extension(input),
            _ => return false,
        };
        if known.is_none() {
            lost.add(Loss::Rule);
        }
        true
    }

    pub fn finish(mut self) -> Vec<ConditionalRule> {
        // Сортировка устойчивая: у старых правил порядок задаёт запись.
        self.list.sort_by_key(|own| own.priority);
        self.list.into_iter().map(|own| own.rule).collect()
    }

    fn start(&mut self, mut input: Bytes) -> Option<()> {
        self.ranges.clear();
        self.count = 0;
        input.skip(2)?;
        self.group = input.u16()? >> 1;
        input.skip(8)?;
        self.ranges = sheet::areas(&mut input)?;
        Some(())
    }

    fn formula(&self, tokens: &[u8]) -> Option<String> {
        if tokens.is_empty() {
            return None;
        }
        let base = origin(&self.ranges);
        self.globals.links.tokens(tokens, &[], base, false).text()
    }

    fn put(&mut self, condition: Condition, format: RuleFormat, stops: bool, priority: u16) {
        let mut rule = ConditionalRule::new(self.ranges.clone(), condition);
        rule.format = format;
        rule.stops = stops;
        self.list.push(Ranked {
            priority,
            group: self.group,
            index: self.count,
            rule,
        });
    }

    fn old(&mut self, mut input: Bytes) -> Option<()> {
        let index = self.count;
        self.count += 1;
        let [kind, operator] = input.array()?;
        let sizes = [usize::from(input.u16()?), usize::from(input.u16()?)];
        let format = format::read(&mut input.clone(), self.globals)?;
        let place = input.len().checked_sub(sizes[0] + sizes[1])?;
        input.skip(place)?;
        let parts = Parts {
            kind,
            operator,
            template: 0,
            formulas: [input.take(sizes[0])?, input.take(sizes[1])?],
            parameters: [0; 16],
        };
        let condition = self.condition(&parts, Bytes::new(&[]))?;
        // Прежние версии останавливались на первом подошедшем правиле.
        self.put(condition, format, true, 0);
        self.list.last_mut()?.index = index;
        Some(())
    }

    fn new_rule(&mut self, mut input: Bytes) -> Option<()> {
        input.skip(12)?;
        let [kind, operator] = input.array()?;
        let sizes = [usize::from(input.u16()?), usize::from(input.u16()?)];
        let format = self.extended(&mut input)?;
        let formulas = [input.take(sizes[0])?, input.take(sizes[1])?];
        let active = usize::from(input.u16()?);
        input.skip(active)?;
        let flags = input.u8()?;
        let (priority, template) = (input.u16()?, input.u16()?);
        let size = usize::from(input.u8()?);
        let own = input.take(size)?;
        let mut parameters = [0; 16];
        parameters[..size.min(16)].copy_from_slice(&own[..size.min(16)]);
        let parts = Parts {
            kind,
            operator,
            template,
            formulas,
            parameters,
        };
        let condition = self.condition(&parts, input)?;
        self.put(condition, format, flags & 2 != 0, priority);
        Some(())
    }

    /// Оформление с точными цветами за ним.
    fn extended(&self, input: &mut Bytes) -> Option<RuleFormat> {
        let size = input.u32()? as usize;
        if size == 0 {
            input.skip(2)?;
            return Some(RuleFormat::default());
        }
        let mut data = Bytes::new(input.take(size)?);
        let mut output = format::read(&mut data, self.globals)?;
        self.exact(data, &mut output);
        Some(output)
    }

    fn exact(&self, mut data: Bytes, output: &mut RuleFormat) -> Option<()> {
        data.skip(6)?;
        for _ in 0..data.u16()? {
            let kind = data.u16()?;
            let size = usize::from(data.u16()?).checked_sub(4)?;
            let mut own = Bytes::new(data.take(size)?);
            let slot = match kind {
                4 | 5 => &mut output.fill,
                0x0D => &mut output.color,
                _ => continue,
            };
            if let Some(color) = self.globals.palette.full(&mut own) {
                *slot = Some(color);
            }
        }
        Some(())
    }

    /// Уточнение старого правила: порядок, остановка и точные цвета.
    fn extension(&mut self, mut input: Bytes) -> Option<()> {
        input.skip(12)?;
        let is_new = input.u32()? != 0;
        let group = input.u16()?;
        if is_new {
            // Само правило стоит в следующей записи и относится к области,
            // названной здесь.
            let known = self.list.iter().find(|own| own.group == group);
            if let Some(known) = known {
                self.ranges.clone_from(&known.rule.ranges);
                self.group = group;
            }
            return Some(());
        }
        let index = input.u16()?;
        let [_, template] = input.array()?;
        let priority = input.u16()?;
        let [flags, has_format] = input.array()?;
        let format = if has_format != 0 {
            Some(self.extended(&mut input)?)
        } else {
            None
        };
        let known = self.list.iter_mut();
        let own = known
            .into_iter()
            .find(|own| (own.group, own.index) == (group, index))?;
        own.priority = priority;
        own.rule.stops = flags & 2 != 0;
        if let Some(format) = format {
            own.rule.format = format;
        }
        if let Some(condition) = standard(u16::from(template), &input_parameters(&mut input)) {
            own.rule.condition = condition;
        }
        Some(())
    }

    fn condition(&self, parts: &Parts, input: Bytes) -> Option<Condition> {
        if let Some(condition) = standard(parts.template, &parts.parameters) {
            return Some(condition);
        }
        match parts.kind {
            1 => {
                let comparison = match parts.operator {
                    1 => Comparison::Between,
                    2 => Comparison::NotBetween,
                    3 => Comparison::Equal,
                    4 => Comparison::NotEqual,
                    5 => Comparison::Greater,
                    6 => Comparison::Less,
                    7 => Comparison::GreaterOrEqual,
                    8 => Comparison::LessOrEqual,
                    _ => return None,
                };
                Some(Condition::Compare {
                    comparison,
                    first: self.formula(parts.formulas[0])?,
                    second: match comparison.is_pair() {
                        true => Some(self.formula(parts.formulas[1])?),
                        false => None,
                    },
                })
            }
            2 => Some(Condition::Formula(self.formula(parts.formulas[0])?)),
            3 => self.scale(input),
            4 => self.bar(input),
            5 => top(input),
            6 => self.icons(input),
            _ => None,
        }
    }

    fn bound(&self, input: &mut Bytes) -> Option<Bound> {
        let kind = match input.u8()? {
            1 => BoundKind::Number,
            2 => BoundKind::Least,
            3 => BoundKind::Greatest,
            4 => BoundKind::Percent,
            5 => BoundKind::Percentile,
            7 => BoundKind::Formula,
            _ => return None,
        };
        let size = usize::from(input.u16()?);
        let tokens = input.take(size)?;
        if size > 0 {
            return Some(Bound::new(kind, self.formula(tokens)?));
        }
        if !Bound::of(kind).has_value() {
            return Some(Bound::of(kind));
        }
        Some(Bound::new(kind, input.f64()?.to_string()))
    }

    fn scale(&self, mut input: Bytes) -> Option<Condition> {
        input.skip(3)?;
        let [count, colors, _] = input.array()?;
        let mut bounds = Vec::new();
        for _ in 0..count {
            bounds.push(self.bound(&mut input)?);
            input.skip(8)?;
        }
        let mut stops = Vec::new();
        for bound in bounds.into_iter().take(usize::from(colors)) {
            input.skip(8)?;
            let color = self.globals.palette.precise(&mut input);
            stops.push(ScaleStop {
                bound,
                color: color.unwrap_or([0xFF; 3]),
            });
        }
        (stops.len() >= 2).then_some(Condition::Scale(stops))
    }

    fn bar(&self, mut input: Bytes) -> Option<Condition> {
        input.skip(3)?;
        let [flags, least, most] = input.array()?;
        let color = self.globals.palette.precise(&mut input);
        let (low, high) = (self.bound(&mut input)?, self.bound(&mut input)?);
        let mut bar = DataBar::new(color.unwrap_or([0x63, 0x8E, 0xC6]));
        (bar.low, bar.high) = (low, high);
        // Отрицательных полос Excel 2007 не различал.
        bar.negative = None;
        bar.hides_value = flags & 2 == 0;
        bar.lengths = (u32::from(least), u32::from(most));
        Some(Condition::Bar(bar))
    }

    fn icons(&self, mut input: Bytes) -> Option<Condition> {
        input.skip(3)?;
        let [count, set, flags] = input.array()?;
        let set = *IconSet::ALL.get(usize::from(set))?;
        let mut bounds = Vec::new();
        for _ in 0..count {
            let bound = self.bound(&mut input)?;
            bounds.push((bound, input.u8()? != 0));
            input.skip(4)?;
        }
        (bounds.len() == set.count()).then_some(Condition::Icons(IconRule {
            set,
            bounds,
            is_reversed: flags & 4 != 0,
            hides_value: flags & 1 != 0,
        }))
    }
}

fn input_parameters(input: &mut Bytes) -> [u8; 16] {
    let mut output = [0; 16];
    let size = usize::from(input.u8().unwrap_or(0)).min(16);
    if let Some(own) = input.take(size) {
        output[..size].copy_from_slice(own);
    }
    output
}

fn top(mut input: Bytes) -> Option<Condition> {
    input.skip(3)?;
    let flags = input.u8()?;
    Some(Condition::Top {
        count: u32::from(input.u16()?),
        is_percent: flags & 2 != 0,
        is_bottom: flags & 1 == 0,
    })
}

/// Готовое правило Excel 2007. Его формула дублирует образец. Проверка текста
/// остаётся формулой: искомые слова записаны только в ней.
fn standard(template: u16, parameters: &[u8; 16]) -> Option<Condition> {
    let period = |period| Some(Condition::Period(period));
    let average = |is_below, includes_equal| {
        Some(Condition::Average {
            is_below,
            includes_equal,
            deviations: u32::from(u16::from_le_bytes([parameters[0], parameters[1]])),
        })
    };
    match template {
        7 => Some(Condition::Repeated { is_unique: true }),
        27 => Some(Condition::Repeated { is_unique: false }),
        9 => Some(Condition::Blank(true)),
        10 => Some(Condition::Blank(false)),
        11 => Some(Condition::Error(true)),
        12 => Some(Condition::Error(false)),
        15 => period(Period::Today),
        16 => period(Period::Tomorrow),
        17 => period(Period::Yesterday),
        18 => period(Period::LastSevenDays),
        19 => period(Period::LastMonth),
        20 => period(Period::NextMonth),
        21 => period(Period::ThisWeek),
        22 => period(Period::NextWeek),
        23 => period(Period::LastWeek),
        24 => period(Period::ThisMonth),
        25 => average(false, false),
        26 => average(true, false),
        29 => average(false, true),
        30 => average(true, true),
        _ => None,
    }
}
