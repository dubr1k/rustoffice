//! Печать: поля, лист бумаги, колонтитулы и разрывы страниц.

use ro_codecs::bytes::{Bytes, Put};
use ro_codecs::xml::escape_text;

use crate::ids;
use crate::record::{Fields, PutFields, bits, put};
use crate::xml::{Element, Tag, number, word};

const MARGINS: [&str; 6] = ["left", "right", "top", "bottom", "header", "footer"];
const ERRORS: &[&str] = &["displayed", "blank", "dash", "NA"];

/// Верхние и нижние колонтитулы в порядке записи.
const HEADERS: [&str; 6] = [
    "oddHeader",
    "oddFooter",
    "evenHeader",
    "evenFooter",
    "firstHeader",
    "firstFooter",
];

pub fn read_margins(mut input: Bytes) -> Option<String> {
    let mut tag = Tag::new("pageMargins");
    for name in MARGINS {
        tag = tag.with(name, number(input.f64()?));
    }
    let mut output = String::new();
    tag.empty(&mut output);
    Some(output)
}

pub fn put_margins(sheet: Element, output: &mut Vec<u8>) {
    if let Some(node) = sheet.child("pageMargins") {
        let mut data = Vec::new();
        for name in MARGINS {
            data.put_f64(node.number(name).unwrap_or(0.75));
        }
        put(output, ids::MARGINS, &data);
    }
}

pub fn read_options(mut input: Bytes) -> Option<String> {
    let flags = input.u16()?;
    let on = |bit: u16| flags >> bit & 1 != 0;
    let mut output = String::new();
    if flags & 0x0F != 0 {
        Tag::new("printOptions")
            .on("horizontalCentered", on(0))
            .on("verticalCentered", on(1))
            .on("headings", on(2))
            .on("gridLines", on(3))
            .empty(&mut output);
    }
    Some(output)
}

pub fn put_options(sheet: Element, output: &mut Vec<u8>) {
    if let Some(node) = sheet.child("printOptions") {
        let flags = [
            "horizontalCentered",
            "verticalCentered",
            "headings",
            "gridLines",
        ];
        let flags = bits(&flags.map(|name| node.flag(name, false)));
        put(output, ids::PRINT_OPTIONS, &(flags as u16).to_le_bytes());
    }
}

/// Настройки страницы. `keeps` решает, осталась ли в файле часть с
/// настройками принтера.
pub fn read_setup(mut input: Bytes, keeps: impl Fn(&str) -> bool) -> Option<String> {
    let (paper, scale) = (input.u32()?, input.u32()?);
    let (across, down) = (input.u32()?, input.u32()?);
    let copies = input.u32()?;
    let start = input.i32()?;
    let (width, height) = (input.u32()?, input.u32()?);
    let flags = input.u16()?;
    let printer = input.maybe_string()?;
    let on = |bit: u16| flags >> bit & 1 != 0;
    let printer = printer.filter(|id| !id.is_empty() && keeps(id));
    let mut output = String::new();
    Tag::new("pageSetup")
        .with("paperSize", paper)
        .maybe("scale", (scale != 100 && scale != 0).then_some(scale))
        .maybe("firstPageNumber", on(7).then_some(start))
        .maybe("fitToWidth", (width != 1).then_some(width))
        .maybe("fitToHeight", (height != 1).then_some(height))
        .maybe("pageOrder", on(0).then_some("overThenDown"))
        .maybe("orientation", orientation(on(6), on(1)))
        .on("blackAndWhite", on(3))
        .on("draft", on(4))
        .maybe(
            "cellComments",
            on(5).then_some(if on(8) { "atEnd" } else { "asDisplayed" }),
        )
        .on("useFirstPageNumber", on(7))
        .maybe(
            "errors",
            word(ERRORS, u32::from(flags >> 9 & 3)).filter(|_| flags >> 9 & 3 != 0),
        )
        .maybe("horizontalDpi", (across != 0).then_some(across))
        .maybe("verticalDpi", (down != 0).then_some(down))
        .maybe("copies", (copies > 1).then_some(copies))
        .maybe_text("r:id", printer.as_deref())
        .empty(&mut output);
    Some(output)
}

fn orientation(is_unknown: bool, is_landscape: bool) -> Option<&'static str> {
    (!is_unknown).then_some(if is_landscape {
        "landscape"
    } else {
        "portrait"
    })
}

pub fn put_setup(sheet: Element, output: &mut Vec<u8>) {
    let Some(node) = sheet.child("pageSetup") else {
        return;
    };
    let value = |name: &str, default: u32| node.number(name).unwrap_or(default);
    let mut data = Vec::new();
    data.put_u32(value("paperSize", 1));
    data.put_u32(value("scale", 100).clamp(10, 400));
    data.put_u32(value("horizontalDpi", 600));
    data.put_u32(value("verticalDpi", 600));
    data.put_u32(value("copies", 1).clamp(1, 32_767));
    let start: i32 = node.number("firstPageNumber").unwrap_or(1);
    data.put_i32(start.clamp(-32_765, 32_767));
    data.put_u32(value("fitToWidth", 1).min(32_767));
    data.put_u32(value("fitToHeight", 1).min(32_767));
    let orientation = node.attribute("orientation");
    let comments = node.attribute("cellComments");
    let flags = bits(&[
        node.attribute("pageOrder").as_deref() == Some("overThenDown"),
        orientation.as_deref() == Some("landscape"),
        false,
        node.flag("blackAndWhite", false),
        node.flag("draft", false),
        matches!(comments.as_deref(), Some("asDisplayed" | "atEnd")),
        orientation.is_none_or(|word| word == "default"),
        node.flag("useFirstPageNumber", false),
        comments.as_deref() == Some("atEnd"),
    ]);
    let errors = node.choice("errors", ERRORS).unwrap_or(0);
    data.put_u16((flags | errors << 9) as u16);
    data.put_maybe(Some(&node.relation().unwrap_or_default()));
    put(output, ids::PAGE_SETUP, &data);
}

/// Настройки страницы листа диаграммы.
pub fn read_chart_setup(mut input: Bytes, keeps: impl Fn(&str) -> bool) -> Option<String> {
    let paper = input.u32()?;
    let (across, down) = (input.u32()?, input.u32()?);
    let copies = input.u32()?;
    let start = input.i16()?;
    let flags = input.u16()?;
    let printer = input.maybe_string()?;
    let on = |bit: u16| flags >> bit & 1 != 0;
    let printer = printer.filter(|id| !id.is_empty() && keeps(id));
    let mut output = String::new();
    Tag::new("pageSetup")
        .with("paperSize", paper)
        .maybe("firstPageNumber", on(4).then_some(start))
        .maybe("orientation", orientation(on(3), on(0)))
        .on("blackAndWhite", on(2))
        .on("draft", on(5))
        .on("useFirstPageNumber", on(4))
        .maybe("horizontalDpi", (across != 0).then_some(across))
        .maybe("verticalDpi", (down != 0).then_some(down))
        .maybe("copies", (copies > 1).then_some(copies))
        .maybe_text("r:id", printer.as_deref())
        .empty(&mut output);
    Some(output)
}

pub fn put_chart_setup(sheet: Element, output: &mut Vec<u8>) {
    let Some(node) = sheet.child("pageSetup") else {
        return;
    };
    let value = |name: &str, default: u32| node.number(name).unwrap_or(default);
    let mut data = Vec::new();
    data.put_u32(value("paperSize", 1));
    data.put_u32(value("horizontalDpi", 600));
    data.put_u32(value("verticalDpi", 600));
    data.put_u32(value("copies", 1).clamp(1, 32_767));
    let start: i16 = node.number("firstPageNumber").unwrap_or(1);
    data.put_u16(start as u16);
    let orientation = node.attribute("orientation");
    let flags = bits(&[
        orientation.as_deref() == Some("landscape"),
        false,
        node.flag("blackAndWhite", false),
        orientation.is_none_or(|word| word == "default"),
        node.flag("useFirstPageNumber", false),
        node.flag("draft", false),
    ]);
    data.put_u16(flags as u16);
    data.put_maybe(Some(&node.relation().unwrap_or_default()));
    put(output, ids::CHART_SHEET_PAGE, &data);
}

pub fn read_header(mut input: Bytes) -> Option<String> {
    let flags = input.u16()?;
    let on = |bit: u16| flags >> bit & 1 != 0;
    let mut content = String::new();
    for name in HEADERS {
        if let Some(text) = input.maybe_string()?.filter(|text| !text.is_empty()) {
            Tag::new(name).around(&escape_text(&text), &mut content);
        }
    }
    let mut output = String::new();
    Tag::new("headerFooter")
        .on("differentOddEven", on(0))
        .on("differentFirst", on(1))
        .off("scaleWithDoc", on(2))
        .off("alignWithMargins", on(3))
        .around(&content, &mut output);
    Some(output)
}

pub fn put_header(sheet: Element, output: &mut Vec<u8>) {
    let Some(node) = sheet.child("headerFooter") else {
        return;
    };
    let mut data = Vec::new();
    data.put_u16(bits(&[
        node.flag("differentOddEven", false),
        node.flag("differentFirst", false),
        node.flag("scaleWithDoc", true),
        node.flag("alignWithMargins", true),
    ]) as u16);
    for name in HEADERS {
        let text = node.child(name).map(Element::content);
        data.put_maybe(text.as_deref());
    }
    put(output, ids::BEGIN_HEADER, &data);
    put(output, ids::END_HEADER, &[]);
}

pub fn read_break(mut input: Bytes, output: &mut String) -> Option<bool> {
    let index = input.u32()?;
    let (start, end) = (input.u32()?, input.u32()?);
    let is_manual = input.u32()? != 0;
    let is_pivot = input.u32()? != 0;
    Tag::new("brk")
        .with("id", index)
        .maybe("min", (start != 0).then_some(start))
        .maybe("max", (end != 0).then_some(end))
        .on("man", is_manual)
        .on("pt", is_pivot)
        .empty(output);
    Some(is_manual)
}

/// Разрывы строк или столбцов: разметка и число заданных вручную.
pub fn write_breaks(name: &'static str, content: &str, counts: (u32, u32)) -> String {
    let mut output = String::new();
    if !content.is_empty() {
        Tag::new(name)
            .with("count", counts.0)
            .with("manualBreakCount", counts.1)
            .around(content, &mut output);
    }
    output
}

pub fn put_breaks(sheet: Element, output: &mut Vec<u8>) {
    for (name, begin) in [
        ("rowBreaks", ids::BEGIN_ROW_BREAKS),
        ("colBreaks", ids::BEGIN_COLUMN_BREAKS),
    ] {
        // Записываются только разрывы, поставленные вручную: остальные Excel
        // расставляет сам.
        let list = sheet.child(name);
        let breaks: Vec<Element> = list
            .into_iter()
            .flat_map(|list| list.all("brk"))
            .filter(|node| node.flag("man", false))
            .take(1023)
            .collect();
        if breaks.is_empty() {
            continue;
        }
        let mut data = Vec::new();
        data.put_u32(breaks.len() as u32);
        data.put_u32(breaks.len() as u32);
        put(output, begin, &data);
        for node in breaks {
            let mut data = Vec::new();
            for name in ["id", "min", "max"] {
                data.put_u32(node.number(name).unwrap_or(0));
            }
            data.put_u32(1);
            data.put_u32(u32::from(node.flag("pt", false)));
            put(output, ids::BREAK, &data);
        }
        put(output, begin + 1, &[]);
    }
}
