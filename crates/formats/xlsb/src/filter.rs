//! Автофильтр и порядок сортировки листа или таблицы.

use ro_codecs::bytes::{Bytes, Put};

use crate::ids;
use crate::record::{Fields, PutFields, Record, bits, put};
use crate::xml::{Element, Tag, close, number, word};

/// Наборы значков по номерам записи.
pub const ICONS: &[&str] = &[
    "3Arrows",
    "3ArrowsGray",
    "3Flags",
    "3TrafficLights1",
    "3TrafficLights2",
    "3Signs",
    "3Symbols",
    "3Symbols2",
    "4Arrows",
    "4ArrowsGray",
    "4RedToBlack",
    "4Rating",
    "4TrafficLights",
    "5Arrows",
    "5ArrowsGray",
    "5Rating",
    "5Quarters",
];

const DYNAMIC: &[&str] = &[
    "null",
    "aboveAverage",
    "belowAverage",
    "",
    "",
    "",
    "",
    "",
    "tomorrow",
    "today",
    "yesterday",
    "nextWeek",
    "thisWeek",
    "lastWeek",
    "nextMonth",
    "thisMonth",
    "lastMonth",
    "nextQuarter",
    "thisQuarter",
    "lastQuarter",
    "nextYear",
    "thisYear",
    "lastYear",
    "yearToDate",
    "Q1",
    "Q2",
    "Q3",
    "Q4",
    "M1",
    "M2",
    "M3",
    "M4",
    "M5",
    "M6",
    "M7",
    "M8",
    "M9",
    "M10",
    "M11",
    "M12",
];

const OPERATORS: &[&str] = &[
    "",
    "lessThan",
    "equal",
    "lessThanOrEqual",
    "greaterThan",
    "notEqual",
    "greaterThanOrEqual",
];

const GROUPINGS: &[&str] = &["year", "month", "day", "hour", "minute", "second"];
const PARTS: [&str; 6] = ["year", "month", "day", "hour", "minute", "second"];
const SORTS: &[&str] = &["value", "cellColor", "fontColor", "icon"];

/// Переводит запись фильтра или сортировки. Возвращает `false`, если запись
/// к ним не относится.
pub fn read(record: Record, output: &mut String) -> bool {
    match record.id {
        ids::END_FILTER => close("autoFilter", output),
        ids::END_FILTER_COLUMN => close("filterColumn", output),
        ids::END_FILTER_VALUES => close("filters", output),
        ids::END_FILTER_RULES => close("customFilters", output),
        ids::END_SORT => close("sortState", output),
        ids::END_SORT_CONDITION => {}
        ids::BEGIN_FILTER..=ids::FILTER_DATE | ids::BEGIN_SORT | ids::BEGIN_SORT_CONDITION => {
            // Начало группы открывается и у повреждённой записи: конец группы
            // запишется в любом случае.
            if open(record, output).is_none() {
                fallback(record.id, output);
            }
        }
        _ => return false,
    }
    true
}

fn fallback(id: u16, output: &mut String) {
    match id {
        ids::BEGIN_FILTER => Tag::new("autoFilter").open(output),
        ids::BEGIN_FILTER_COLUMN => Tag::new("filterColumn").with("colId", 0).open(output),
        ids::BEGIN_FILTER_VALUES => Tag::new("filters").open(output),
        ids::BEGIN_FILTER_RULES => Tag::new("customFilters").open(output),
        ids::BEGIN_SORT => Tag::new("sortState").with("ref", "A1").open(output),
        _ => {}
    }
}

fn open(record: Record, output: &mut String) -> Option<()> {
    let mut input = record.data;
    match record.id {
        ids::BEGIN_FILTER => {
            Tag::new("autoFilter")
                .with("ref", input.range()?)
                .open(output);
        }
        ids::BEGIN_FILTER_COLUMN => {
            let column = input.u32()?;
            let flags = input.u16()?;
            Tag::new("filterColumn")
                .with("colId", column)
                .on("hiddenButton", flags & 1 != 0)
                .off("showButton", flags & 2 == 0)
                .open(output);
        }
        ids::BEGIN_FILTER_VALUES => {
            let has_blank = input.u32()? != 0;
            Tag::new("filters").on("blank", has_blank).open(output);
        }
        ids::FILTER_VALUE => {
            Tag::new("filter")
                .text("val", &input.string()?)
                .empty(output);
        }
        ids::FILTER_COLOR => {
            let look = input.u32()?;
            let is_fill = input.u32()? != 0;
            Tag::new("colorFilter")
                .with("dxfId", look)
                .off("cellColor", is_fill)
                .empty(output);
        }
        ids::FILTER_ICON => {
            let set = word(ICONS, input.u32()?)?;
            let icon = input.u32()?;
            Tag::new("iconFilter")
                .with("iconSet", set)
                .maybe("iconId", (icon != u32::MAX).then_some(icon))
                .empty(output);
        }
        ids::FILTER_TOP => {
            let flags = input.u8()?;
            let (value, edge) = (input.f64()?, input.f64()?);
            Tag::new("top10")
                .off("top", flags & 1 != 0)
                .on("percent", flags & 2 != 0)
                .with("val", number(value))
                .maybe("filterVal", (flags & 4 != 0).then(|| number(edge)))
                .empty(output);
        }
        ids::FILTER_DYNAMIC => {
            let kind = input.u32()?;
            let is_ready = input.u8()? & 1 != 0;
            let (low, high) = (input.f64()?, input.f64()?);
            let is_range = (8..=0x17).contains(&kind);
            Tag::new("dynamicFilter")
                .with("type", word(DYNAMIC, kind)?)
                .maybe("val", is_ready.then(|| number(low)))
                .maybe("maxVal", (is_ready && is_range).then(|| number(high)))
                .empty(output);
        }
        ids::BEGIN_FILTER_RULES => {
            let is_and = input.u32()? == 0;
            Tag::new("customFilters").on("and", is_and).open(output);
        }
        ids::FILTER_RULE => rule(input, output)?,
        ids::FILTER_DATE => date(input, output)?,
        ids::BEGIN_SORT => {
            let flags = input.u16()?;
            Tag::new("sortState")
                .on("columnSort", flags & 1 != 0)
                .on("caseSensitive", flags & 2 != 0)
                .maybe("sortMethod", (flags & 4 != 0).then_some("stroke"))
                .with("ref", input.range()?)
                .open(output);
        }
        ids::BEGIN_SORT_CONDITION => {
            let flags = input.u16()?;
            let range = input.range()?;
            let (first, second) = (input.u32()?, input.u32()?);
            let list = input.maybe_string()?;
            let kind = u32::from(flags >> 1 & 0x0F);
            let icons = word(ICONS, first).filter(|_| kind == 3);
            Tag::new("sortCondition")
                .on("descending", flags & 1 != 0)
                .maybe("sortBy", word(SORTS, kind).filter(|_| kind != 0))
                .with("ref", range)
                .maybe_text("customList", list.as_deref().filter(|_| kind == 0))
                .maybe("dxfId", matches!(kind, 1 | 2).then_some(first))
                .maybe("iconSet", icons)
                .maybe("iconId", icons.map(|_| second))
                .empty(output);
        }
        _ => {}
    }
    Some(())
}

fn rule(mut input: Bytes, output: &mut String) -> Option<()> {
    let kind = input.u8()?;
    let operator = word(OPERATORS, u32::from(input.u8()?))?;
    let raw: [u8; 8] = input.array()?;
    let value = match kind {
        0x04 => number(f64::from_le_bytes(raw)),
        0x06 => input.string()?,
        0x08 => u8::from(raw[0] != 0).to_string(),
        0x0C => String::new(),
        // Так XLSX записывает условие «не пусто».
        0x0E => " ".to_owned(),
        _ => return None,
    };
    let operator = if kind == 0x0E { "notEqual" } else { operator };
    Tag::new("customFilter")
        .maybe("operator", (operator != "equal").then_some(operator))
        .text("val", &value)
        .empty(output);
    Some(())
}

fn date(mut input: Bytes, output: &mut String) -> Option<()> {
    let (year, month) = (input.u16()?, input.u16()?);
    let day = input.u32()?;
    let rest = [input.u16()?, input.u16()?, input.u16()?].map(u32::from);
    input.skip(6)?;
    let grouping = input.u32()?;
    let values = [
        u32::from(year),
        u32::from(month),
        day,
        rest[0],
        rest[1],
        rest[2],
    ];
    let mut tag = Tag::new("dateGroupItem");
    for (name, value) in PARTS.iter().zip(values).take(grouping as usize + 1) {
        tag = tag.with(name, value);
    }
    tag.with("dateTimeGrouping", word(GROUPINGS, grouping)?)
        .empty(output);
    Some(())
}

/// Записывает фильтр и сортировку, вложенные в элемент листа или таблицы.
pub fn put_all(owner: Element, output: &mut Vec<u8>) {
    let filter = owner.child("autoFilter");
    if let Some(filter) = filter {
        put_filter(filter, output);
    }
    let nested = filter.and_then(|filter| filter.child("sortState"));
    if let Some(sort) = nested.or_else(|| owner.child("sortState")) {
        put_sort(sort, output);
    }
}

fn put_filter(filter: Element, output: &mut Vec<u8>) {
    let ranges = crate::view::ranges(filter, "ref");
    let Some(range) = ranges.first() else {
        return;
    };
    let mut data = Vec::new();
    data.put_range(*range);
    put(output, ids::BEGIN_FILTER, &data);
    for column in filter.all("filterColumn") {
        let mut data = Vec::new();
        data.put_u32(column.number("colId").unwrap_or(0));
        let is_hidden = column.flag("hiddenButton", false);
        let is_shown = column.flag("showButton", true);
        data.put_u16(bits(&[is_hidden, !is_shown]) as u16);
        put(output, ids::BEGIN_FILTER_COLUMN, &data);
        for condition in column.elements() {
            put_condition(condition, output);
        }
        put(output, ids::END_FILTER_COLUMN, &[]);
    }
    put(output, ids::END_FILTER, &[]);
}

fn put_condition(node: Element, output: &mut Vec<u8>) {
    let mut data = Vec::new();
    match node.name() {
        "filters" => {
            data.put_u32(u32::from(node.flag("blank", false)));
            data.put_u32(0);
            put(output, ids::BEGIN_FILTER_VALUES, &data);
            for item in node.elements() {
                put_value(item, output);
            }
            put(output, ids::END_FILTER_VALUES, &[]);
        }
        "colorFilter" => {
            data.put_u32(node.number("dxfId").unwrap_or(0));
            data.put_u32(u32::from(node.flag("cellColor", true)));
            put(output, ids::FILTER_COLOR, &data);
        }
        "iconFilter" => {
            if let Some(set) = node.choice("iconSet", ICONS) {
                data.put_u32(set);
                data.put_u32(node.number("iconId").unwrap_or(u32::MAX));
                put(output, ids::FILTER_ICON, &data);
            }
        }
        "top10" => {
            let edge: Option<f64> = node.number("filterVal");
            data.put_u8(bits(&[
                node.flag("top", true),
                node.flag("percent", false),
                edge.is_some(),
            ]) as u8);
            data.put_f64(node.number("val").unwrap_or(10.0));
            data.put_f64(edge.unwrap_or(0.0));
            put(output, ids::FILTER_TOP, &data);
        }
        "dynamicFilter" => {
            let kind = node.choice("type", DYNAMIC).unwrap_or(0);
            let value: Option<f64> = node.number("val");
            data.put_u32(kind);
            let is_ready = value.is_some() && (1..=0x17).contains(&kind);
            data.put_u8(u8::from(is_ready));
            data.put_f64(value.filter(|_| is_ready).unwrap_or(0.0));
            let high: Option<f64> = node.number("maxVal");
            data.put_f64(high.filter(|_| is_ready && kind >= 8).unwrap_or(0.0));
            put(output, ids::FILTER_DYNAMIC, &data);
        }
        "customFilters" => {
            data.put_u32(u32::from(!node.flag("and", false)));
            put(output, ids::BEGIN_FILTER_RULES, &data);
            for item in node.all("customFilter") {
                put(output, ids::FILTER_RULE, &rule_data(item));
            }
            put(output, ids::END_FILTER_RULES, &[]);
        }
        _ => {}
    }
}

fn put_value(item: Element, output: &mut Vec<u8>) {
    let mut data = Vec::new();
    if item.name() == "filter" {
        data.put_string(&item.attribute("val").unwrap_or_default());
        put(output, ids::FILTER_VALUE, &data);
        return;
    }
    let value = |name: &str| item.number::<u32>(name).unwrap_or(0);
    data.put_u16(value("year") as u16);
    data.put_u16(value("month") as u16);
    data.put_u32(value("day"));
    for name in ["hour", "minute", "second"] {
        data.put_u16(value(name) as u16);
    }
    data.put(&[0; 6]);
    data.put_u32(item.choice("dateTimeGrouping", GROUPINGS).unwrap_or(0));
    put(output, ids::FILTER_DATE, &data);
}

fn rule_data(item: Element) -> Vec<u8> {
    let text = item.attribute("val").unwrap_or_default();
    let operator = item.choice("operator", OPERATORS).unwrap_or(2) as u8;
    let number: Option<f64> = text.parse().ok().filter(|value: &f64| value.is_finite());
    let mut data = Vec::new();
    match (number, text.as_ref()) {
        (Some(value), _) => {
            data.put(&[0x04, operator]);
            data.put_f64(value);
        }
        (None, " ") if operator == 5 => {
            data.put(&[0x0E, operator]);
            data.put(&[0; 8]);
        }
        (None, "") => {
            data.put(&[0x0C, operator]);
            data.put(&[0; 8]);
        }
        (None, text) => {
            data.put(&[0x06, operator]);
            data.put(&[0; 8]);
            data.put_string(text);
        }
    }
    data
}

fn put_sort(sort: Element, output: &mut Vec<u8>) {
    let ranges = crate::view::ranges(sort, "ref");
    let Some(range) = ranges.first() else {
        return;
    };
    let mut data = Vec::new();
    data.put_u16(bits(&[
        sort.flag("columnSort", false),
        sort.flag("caseSensitive", false),
        sort.attribute("sortMethod")
            .is_some_and(|method| method != "none"),
    ]) as u16);
    data.put_range(*range);
    put(output, ids::BEGIN_SORT, &data);
    for condition in sort.all("sortCondition") {
        let ranges = crate::view::ranges(condition, "ref");
        let Some(range) = ranges.first() else {
            continue;
        };
        let kind = condition.choice("sortBy", SORTS).unwrap_or(0);
        let descending = u32::from(condition.flag("descending", false));
        let mut data = Vec::new();
        data.put_u16((descending | kind << 1) as u16);
        data.put_range(*range);
        let (first, second) = match kind {
            0 => (0, 0),
            3 => (
                condition.choice("iconSet", ICONS).unwrap_or(0),
                condition.number("iconId").unwrap_or(0),
            ),
            _ => (condition.number("dxfId").unwrap_or(0), 0),
        };
        data.put_u32(first);
        data.put_u32(second);
        data.put_maybe(condition.attribute("customList").as_deref());
        put(output, ids::BEGIN_SORT_CONDITION, &data);
        put(output, ids::END_SORT_CONDITION, &[]);
    }
    put(output, ids::END_SORT, &[]);
}
