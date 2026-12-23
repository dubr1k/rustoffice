//! Условное форматирование.

use ro_calc::{Cell, Range};
use ro_codecs::bytes::{Bytes, Put};
use ro_codecs::xml::escape_text;
use ro_ptg::{Encoded, Kind};

use crate::color::Color;
use crate::context::Context;
use crate::filter::ICONS;
use crate::ids;
use crate::lost::{Loss, Lost};
use crate::record::{Fields, PutFields, Record, bits, put};
use crate::registry::Links;
use crate::view::{ranges, sqref};
use crate::write::cells::put_formula;
use crate::xml::{Element, Tag, close, number, word};

/// Вид правила, номер его образца и слово XLSX.
const KINDS: &[(u32, u32, &str)] = &[
    (1, 0, "cellIs"),
    (2, 1, "expression"),
    (3, 2, "colorScale"),
    (4, 3, "dataBar"),
    (5, 5, "top10"),
    (6, 4, "iconSet"),
    (2, 7, "uniqueValues"),
    (2, 9, "containsBlanks"),
    (2, 10, "notContainsBlanks"),
    (2, 11, "containsErrors"),
    (2, 12, "notContainsErrors"),
    (2, 27, "duplicateValues"),
];

const OPERATORS: &[&str] = &[
    "",
    "between",
    "notBetween",
    "equal",
    "notEqual",
    "greaterThan",
    "lessThan",
    "greaterThanOrEqual",
    "lessThanOrEqual",
];

/// Проверка текста: вид правила и оператор.
const TEXTS: [(&str, &str); 4] = [
    ("containsText", "containsText"),
    ("notContainsText", "notContains"),
    ("beginsWith", "beginsWith"),
    ("endsWith", "endsWith"),
];
const TEXT_TEMPLATE: u32 = 8;

/// Период, номер образца и номер оператора.
const PERIODS: [(&str, u32, u32); 10] = [
    ("today", 15, 0),
    ("tomorrow", 16, 6),
    ("yesterday", 17, 1),
    ("last7Days", 18, 2),
    ("lastMonth", 19, 5),
    ("nextMonth", 20, 8),
    ("thisWeek", 21, 3),
    ("nextWeek", 22, 7),
    ("lastWeek", 23, 4),
    ("thisMonth", 24, 9),
];

/// Правила о среднем: номер образца, «выше», «включая среднее».
const AVERAGES: [(u32, bool, bool); 4] = [
    (25, true, false),
    (26, false, false),
    (29, true, true),
    (30, false, true),
];

const BOUNDS: &[&str] = &[
    "",
    "num",
    "min",
    "max",
    "percent",
    "percentile",
    "",
    "formula",
];

/// Ячейка, от которой отсчитываются ссылки правил: левый верхний угол всех
/// областей.
pub fn origin(ranges: &[Range]) -> Cell {
    let row = ranges.iter().map(|range| range.start.row).min();
    let column = ranges.iter().map(|range| range.start.column).min();
    Cell::new(row.unwrap_or(0), column.unwrap_or(0))
}

/// Перевод правил листа по одной записи.
#[derive(Default)]
pub struct Reader {
    origin: Cell,
    is_open: bool,
    /// Правило, которое программа не поняла: его части пропускаются.
    is_skipped: bool,
}

impl Reader {
    /// Возвращает `false`, если запись к правилам не относится.
    pub fn record(
        &mut self,
        record: Record,
        context: &Context,
        lost: &mut Lost,
        output: &mut String,
    ) -> bool {
        match record.id {
            ids::BEGIN_CONDITIONS => {
                self.is_open = self.start(record.data, output).is_some();
            }
            ids::END_CONDITIONS => {
                if self.is_open {
                    close("conditionalFormatting", output);
                }
            }
            ids::BEGIN_RULE => {
                self.is_skipped =
                    !self.is_open || self.rule(record.data, context, output).is_none();
                if self.is_skipped {
                    lost.add(Loss::Rule);
                }
            }
            ids::BEGIN_ICONS..=ids::THRESHOLD | ids::END_RULE | ids::COLOR if self.is_skipped => {}
            ids::END_RULE => close("cfRule", output),
            ids::BEGIN_ICONS => {
                let mut input = record.data;
                let set = input.u32().and_then(|set| word(ICONS, set));
                let flags = input.u16().unwrap_or(0);
                Tag::new("iconSet")
                    .maybe("iconSet", set)
                    .off("showValue", flags & 2 == 0)
                    .on("reverse", flags & 4 != 0)
                    .open(output);
            }
            ids::END_ICONS => close("iconSet", output),
            ids::BEGIN_BAR => {
                let mut input = record.data;
                let [least, most, shows] = input.array().unwrap_or([10, 90, 1]);
                Tag::new("dataBar")
                    .maybe("minLength", (least != 10).then_some(least))
                    .maybe("maxLength", (most != 90).then_some(most))
                    .off("showValue", shows != 0)
                    .open(output);
            }
            ids::END_BAR => close("dataBar", output),
            ids::BEGIN_SCALE => output.push_str("<colorScale>"),
            ids::END_SCALE => close("colorScale", output),
            ids::THRESHOLD => {
                if threshold(record.data, self.origin, context, output).is_none() {
                    Tag::new("cfvo").with("type", "min").empty(output);
                }
            }
            ids::COLOR => {
                let mut input = record.data;
                if let Some(color) = Color::read(&mut input).flatten() {
                    color.write("color", output);
                }
            }
            _ => return false,
        }
        true
    }

    fn start(&mut self, mut input: Bytes, output: &mut String) -> Option<()> {
        input.skip(4)?;
        let is_pivot = input.u32()? != 0;
        let areas = input.ranges()?;
        self.origin = origin(&areas);
        Tag::new("conditionalFormatting")
            .on("pivot", is_pivot)
            .with("sqref", sqref(&areas))
            .open(output);
        Some(())
    }

    fn rule(&self, mut input: Bytes, context: &Context, output: &mut String) -> Option<()> {
        let (kind, template) = (input.u32()?, input.u32()?);
        let look = input.u32()?;
        let priority = input.i32()?;
        let parameter = input.u32()?;
        input.skip(8)?;
        let flags = input.u16()?;
        let sizes = [input.u32()?, input.u32()?, input.u32()?];
        let text = input.maybe_string()?;
        let on = |bit: u16| flags >> bit & 1 != 0;
        let mut formulas = Vec::new();
        for size in sizes {
            if size != 0 {
                formulas.push(context.formula(&mut input, self.origin, false).text()?);
            }
        }
        let known = KINDS
            .iter()
            .find(|(own, form, _)| (*own, *form) == (kind, template));
        let period = PERIODS.iter().find(|(_, form, _)| *form == template);
        let average = AVERAGES.iter().find(|(form, ..)| *form == template);
        let tag = Tag::new("cfRule");
        let tag = if let Some((.., word)) = known {
            tag.with("type", word)
        } else if template == TEXT_TEMPLATE {
            let (kind, operator) = TEXTS.get(parameter as usize)?;
            tag.with("type", kind).with("operator", operator)
        } else if let Some((word, ..)) = period {
            tag.with("type", "timePeriod").with("timePeriod", word)
        } else {
            let (_, is_above, has_equal) = average?;
            tag.with("type", "aboveAverage")
                .off("aboveAverage", *is_above)
                .on("equalAverage", *has_equal)
                .maybe("stdDev", (parameter != 0).then_some(parameter))
        };
        let tag = match kind {
            1 => tag.with("operator", word(OPERATORS, parameter)?),
            5 => tag
                .on("percent", on(4))
                .on("bottom", on(3))
                .with("rank", parameter),
            _ => tag,
        };
        tag.maybe("dxfId", (look != u32::MAX).then_some(look))
            .with("priority", priority.max(1))
            .on("stopIfTrue", on(1))
            .maybe_text(
                "text",
                text.as_deref().filter(|_| template == TEXT_TEMPLATE),
            )
            .open(output);
        for formula in formulas {
            output.push_str("<formula>");
            output.push_str(&escape_text(&formula));
            output.push_str("</formula>");
        }
        Some(())
    }
}

fn threshold(mut input: Bytes, origin: Cell, context: &Context, output: &mut String) -> Option<()> {
    let kind = input.u32()?;
    let value = input.f64()?;
    input.skip(4)?;
    let is_inclusive = input.u32()? != 0;
    let size = input.u32()?;
    let text = if size != 0 {
        context.formula(&mut input, origin, false).text()?
    } else {
        number(value)
    };
    Tag::new("cfvo")
        .with("type", word(BOUNDS, kind)?)
        .maybe_text("val", (!matches!(kind, 2 | 3)).then_some(text.as_str()))
        .off("gte", is_inclusive)
        .empty(output);
    Some(())
}

pub fn put_all(sheet: Element, links: &mut Links, lost: &mut Lost, output: &mut Vec<u8>) {
    for group in sheet.all("conditionalFormatting") {
        let areas = ranges(group, "sqref");
        if areas.is_empty() {
            continue;
        }
        let origin = origin(&areas);
        let mut rules = Vec::new();
        let mut count = 0;
        for node in group.all("cfRule") {
            match rule(node, origin, links) {
                Some(mut rule) => {
                    rules.append(&mut rule);
                    count += 1;
                }
                None => lost.add(Loss::Rule),
            }
        }
        if count == 0 {
            continue;
        }
        let mut data = Vec::new();
        data.put_u32(count);
        data.put_u32(u32::from(group.flag("pivot", false)));
        data.put_ranges(&areas);
        put(output, ids::BEGIN_CONDITIONS, &data);
        output.append(&mut rules);
        put(output, ids::END_CONDITIONS, &[]);
    }
}

/// Формула правила. Ссылок на другие листы обычная запись не допускает.
pub fn encode(text: &str, origin: Cell, links: &mut Links) -> Option<Encoded> {
    if crate::outside::refers(text) {
        return None;
    }
    links.encode(text, Kind::Rule, origin)
}

fn rule(node: Element, origin: Cell, links: &mut Links) -> Option<Vec<u8>> {
    let word = node.attribute("type")?;
    let known = KINDS.iter().find(|(.., own)| *own == word);
    let text = TEXTS.iter().position(|(own, _)| *own == word);
    let (kind, template, parameter) = if let Some((kind, template, _)) = known {
        let parameter = match kind {
            1 => node.choice("operator", OPERATORS).unwrap_or(1),
            5 => node.number("rank").unwrap_or(10),
            _ => 0,
        };
        (*kind, *template, parameter)
    } else if let Some(index) = text {
        (2, TEXT_TEMPLATE, index as u32)
    } else if word == "timePeriod" {
        let period = node.attribute("timePeriod")?;
        let (_, template, operator) = PERIODS.iter().find(|(own, ..)| *own == period)?;
        (2, *template, *operator)
    } else if word == "aboveAverage" {
        let wanted = (
            node.flag("aboveAverage", true),
            node.flag("equalAverage", false),
        );
        let (template, ..) = AVERAGES
            .iter()
            .find(|(_, above, equal)| (*above, *equal) == wanted)?;
        (2, *template, node.number("stdDev").unwrap_or(0))
    } else {
        return None;
    };
    let mut formulas = Vec::new();
    for formula in node.all("formula").take(3) {
        formulas.push(encode(&formula.content(), origin, links)?);
    }
    let has_look = !matches!(kind, 3 | 4 | 6);
    let look: Option<u32> = node.number("dxfId").filter(|_| has_look);
    let mut data = Vec::new();
    data.put_u32(kind);
    data.put_u32(template);
    data.put_u32(look.unwrap_or(u32::MAX));
    data.put_i32(node.number("priority").unwrap_or(1).max(1));
    data.put_u32(parameter);
    data.put(&[0; 8]);
    data.put_u16(bits(&[
        false,
        has_look && node.flag("stopIfTrue", false),
        matches!(template, 25 | 29),
        node.flag("bottom", false),
        node.flag("percent", false),
    ]) as u16);
    for index in 0..3 {
        let formula = formulas.get(index);
        data.put_u32(formula.map_or(0, |formula| formula.tokens.len() as u32));
    }
    let own = node.attribute("text").filter(|_| template == TEXT_TEMPLATE);
    data.put_maybe(own.as_deref());
    for formula in &formulas {
        put_formula(formula, &mut data);
    }
    let mut output = Vec::new();
    put(&mut output, ids::BEGIN_RULE, &data);
    details(node, kind, origin, links, &mut output)?;
    put(&mut output, ids::END_RULE, &[]);
    Some(output)
}

/// Значки, гистограмма или шкала внутри правила.
fn details(
    node: Element,
    kind: u32,
    origin: Cell,
    links: &mut Links,
    output: &mut Vec<u8>,
) -> Option<()> {
    let (own, begin, data) = match kind {
        3 => (node.child("colorScale")?, ids::BEGIN_SCALE, Vec::new()),
        4 => {
            let own = node.child("dataBar")?;
            let least = own.number("minLength").unwrap_or(10);
            let most = own.number("maxLength").unwrap_or(90_u8).min(100);
            let shows = u8::from(own.flag("showValue", true));
            (own, ids::BEGIN_BAR, vec![least.min(most), most, shows])
        }
        6 => {
            let own = node.child("iconSet")?;
            let mut data = Vec::new();
            data.put_u32(own.choice("iconSet", ICONS).unwrap_or(3));
            let hides = !own.flag("showValue", true);
            data.put_u16(bits(&[false, hides, own.flag("reverse", false)]) as u16);
            (own, ids::BEGIN_ICONS, data)
        }
        _ => return Some(()),
    };
    put(output, begin, &data);
    for bound in own.all("cfvo") {
        put(
            output,
            ids::THRESHOLD,
            &bound_data(bound, kind == 6, origin, links)?,
        );
    }
    for color in own.all("color") {
        let mut data = Vec::new();
        Color::put_required(Color::of(color), &mut data);
        put(output, ids::COLOR, &data);
    }
    put(output, begin + 1, &[]);
    Some(())
}

fn bound_data(node: Element, is_icon: bool, origin: Cell, links: &mut Links) -> Option<Vec<u8>> {
    let kind = node.choice("type", BOUNDS)?;
    let text = node.attribute("val").unwrap_or_default();
    let value: Option<f64> = text.trim().parse().ok();
    let formula = match value {
        None if !matches!(kind, 2 | 3) => Some(encode(&text, origin, links)?),
        _ => None,
    };
    let mut data = Vec::new();
    data.put_u32(kind);
    data.put_f64(value.unwrap_or(0.0));
    data.put_u32(u32::from(is_icon));
    data.put_u32(u32::from(node.flag("gte", true)));
    match formula {
        Some(formula) => {
            data.put_u32(formula.tokens.len() as u32);
            put_formula(&formula, &mut data);
        }
        None => data.put_u32(0),
    }
    Some(data)
}
