//! Вид листа: масштаб, закрепление, выделение, размеры по умолчанию,
//! столбцы и свойства.

use ro_calc::{Cell, Range};
use ro_codecs::bytes::{Bytes, Put};

use crate::color::Color;
use crate::ids;
use crate::record::{Fields, PutFields, bits, put};
use crate::xml::{Element, Tag, number, word};

const VIEWS: &[&str] = &["normal", "pageBreakPreview", "pageLayout"];
const PANES: &[&str] = &["bottomRight", "topRight", "bottomLeft", "topLeft"];

pub fn sqref(ranges: &[Range]) -> String {
    let ranges: Vec<String> = ranges.iter().map(Range::to_string).collect();
    ranges.join(" ")
}

pub fn ranges(element: Element, name: &str) -> Vec<Range> {
    let text = element.attribute(name).unwrap_or_default();
    text.split_whitespace().filter_map(Range::parse).collect()
}

/// Свойства листа: цвет ярлыка, итоги, подгонка печати.
pub fn read_properties(mut input: Bytes) -> Option<String> {
    let [low, middle, high] = input.array()?;
    let flags = u32::from_le_bytes([low, middle, high, 0]);
    let on = |bit: u32| flags >> bit & 1 != 0;
    let color = Color::read(&mut input)?;
    input.skip(8)?;
    let name = input.string()?;
    let mut content = String::new();
    if let Some(color) = color.filter(|color| !color.is_auto()) {
        color.write("tabColor", &mut content);
    }
    if on(5) || !on(6) || !on(7) || !on(10) {
        Tag::new("outlinePr")
            .on("applyStyles", on(5))
            .off("summaryBelow", on(6))
            .off("summaryRight", on(7))
            .off("showOutlineSymbols", on(10))
            .empty(&mut content);
    }
    if !on(0) || on(8) {
        Tag::new("pageSetUpPr")
            .off("autoPageBreaks", on(0))
            .on("fitToPage", on(8))
            .empty(&mut content);
    }
    let mut output = String::new();
    if !content.is_empty() || !name.is_empty() || on(16) {
        Tag::new("sheetPr")
            .on("filterMode", on(16))
            .maybe_text("codeName", (!name.is_empty()).then_some(name.as_str()))
            .around(&content, &mut output);
    }
    Some(output)
}

pub fn put_properties(sheet: Element, output: &mut Vec<u8>) {
    let node = sheet.child("sheetPr");
    let outline = node.and_then(|node| node.child("outlinePr"));
    let page = node.and_then(|node| node.child("pageSetUpPr"));
    let flag = |node: Option<Element>, name: &str, default: bool| {
        node.map_or(default, |node| node.flag(name, default))
    };
    let flags = bits(&[
        flag(page, "autoPageBreaks", true),
        false,
        false,
        true,
        false,
        flag(outline, "applyStyles", false),
        flag(outline, "summaryBelow", true),
        flag(outline, "summaryRight", true),
        flag(page, "fitToPage", false),
        false,
        flag(outline, "showOutlineSymbols", true),
        false,
        false,
        false,
        false,
        false,
        flag(node, "filterMode", false),
    ]);
    let mut data = Vec::new();
    data.put(&flags.to_le_bytes()[..3]);
    let color = node.and_then(|node| node.child("tabColor"));
    Color::put_required(color.and_then(Color::of), &mut data);
    data.put_u32(u32::MAX);
    data.put_u32(u32::MAX);
    let name = node.and_then(|node| node.attribute("codeName"));
    data.put_string(&name.unwrap_or_default());
    put(output, ids::SHEET_PROPERTIES, &data);
}

pub fn read_view(mut input: Bytes) -> Option<Tag> {
    let flags = input.u16()?;
    let on = |bit: u16| flags >> bit & 1 != 0;
    let kind = input.u32()?;
    let place = Cell::new(input.u32()?, input.u32()?);
    let grid = input.u32()? & 0xFF;
    let scales: [u16; 4] = [input.u16()?, input.u16()?, input.u16()?, input.u16()?];
    let book = input.u32()?;
    let scale = |index: usize| (scales[index] != 0).then_some(scales[index]);
    let is_default = on(9);
    Some(
        Tag::new("sheetView")
            .on("windowProtection", on(0))
            .on("showFormulas", on(1))
            .off("showGridLines", on(2))
            .off("showRowColHeaders", on(3))
            .off("showZeros", on(4))
            .on("rightToLeft", on(5))
            .on("tabSelected", on(6))
            .off("showRuler", on(7))
            .off("showOutlineSymbols", on(8))
            .off("defaultGridColor", is_default)
            .off("showWhiteSpace", !on(10))
            .maybe("view", word(VIEWS, kind).filter(|_| kind != 0))
            .maybe("topLeftCell", (place != Cell::new(0, 0)).then_some(place))
            .maybe("colorId", (!is_default).then_some(grid))
            .maybe("zoomScale", scale(0).filter(|scale| *scale != 100))
            .maybe("zoomScaleNormal", scale(1))
            .maybe("zoomScaleSheetLayoutView", scale(2))
            .maybe("zoomScalePageLayoutView", scale(3))
            .with("workbookViewId", book),
    )
}

pub fn read_pane(mut input: Bytes, output: &mut String) -> Option<()> {
    let (across, down) = (input.f64()?, input.f64()?);
    let place = Cell::new(input.u32()?, input.u32()?);
    let active = input.u32()?;
    let flags = input.u8()?;
    let split = |value: f64| (value != 0.0).then(|| number(value));
    let state = match flags & 3 {
        1 => Some("frozenSplit"),
        2 | 3 => Some("frozen"),
        _ => None,
    };
    Tag::new("pane")
        .maybe("xSplit", split(across))
        .maybe("ySplit", split(down))
        .with("topLeftCell", place)
        .maybe("activePane", word(PANES, active))
        .maybe("state", state)
        .empty(output);
    Some(())
}

pub fn read_selection(mut input: Bytes, output: &mut String) -> Option<()> {
    let pane = input.u32()?;
    let cell = Cell::new(input.u32()?, input.u32()?);
    let index = input.u32()?;
    let ranges = input.ranges()?;
    Tag::new("selection")
        .maybe("pane", word(PANES, pane).filter(|_| pane != 3))
        .with("activeCell", cell)
        .maybe("activeCellId", (index != 0).then_some(index))
        .with("sqref", sqref(&ranges))
        .empty(output);
    Some(())
}

pub fn put_views(sheet: Element, output: &mut Vec<u8>) {
    let Some(list) = sheet.child("sheetViews") else {
        return;
    };
    put(output, ids::BEGIN_VIEWS, &[]);
    for view in list.all("sheetView") {
        put(output, ids::BEGIN_VIEW, &view_data(view));
        if let Some(pane) = view.child("pane") {
            put(output, ids::PANE, &pane_data(pane));
        }
        for selection in view.all("selection").take(4) {
            put(output, ids::SELECTION, &selection_data(selection));
        }
        put(output, ids::END_VIEW, &[]);
    }
    put(output, ids::END_VIEWS, &[]);
}

fn view_data(view: Element) -> Vec<u8> {
    let mut data = Vec::new();
    let is_default = view.flag("defaultGridColor", true);
    let flags = bits(&[
        view.flag("windowProtection", false),
        view.flag("showFormulas", false),
        view.flag("showGridLines", true),
        view.flag("showRowColHeaders", true),
        view.flag("showZeros", true),
        view.flag("rightToLeft", false),
        view.flag("tabSelected", false),
        view.flag("showRuler", true),
        view.flag("showOutlineSymbols", true),
        is_default,
        !view.flag("showWhiteSpace", true),
    ]);
    data.put_u16(flags as u16);
    data.put_u32(view.choice("view", VIEWS).unwrap_or(0));
    let place = cell(view, "topLeftCell");
    data.put_u32(place.row);
    data.put_u32(place.column);
    data.put_u32(view.number("colorId").unwrap_or(64_u32) & 0xFF);
    data.put_u16(view.number("zoomScale").unwrap_or(100));
    for name in [
        "zoomScaleNormal",
        "zoomScaleSheetLayoutView",
        "zoomScalePageLayoutView",
    ] {
        data.put_u16(view.number(name).unwrap_or(0));
    }
    data.put_u32(view.number("workbookViewId").unwrap_or(0));
    data
}

pub fn cell(element: Element, name: &str) -> Cell {
    let cell = element.attribute(name).and_then(|text| Cell::parse(&text));
    cell.unwrap_or(Cell::new(0, 0))
}

fn pane_data(pane: Element) -> Vec<u8> {
    let mut data = Vec::new();
    data.put_f64(pane.number("xSplit").unwrap_or(0.0));
    data.put_f64(pane.number("ySplit").unwrap_or(0.0));
    let place = cell(pane, "topLeftCell");
    data.put_u32(place.row);
    data.put_u32(place.column);
    data.put_u32(pane.choice("activePane", PANES).unwrap_or(3));
    data.put_u8(match pane.attribute("state").as_deref() {
        Some("frozenSplit") => 1,
        Some("frozen") => 2,
        _ => 0,
    });
    data
}

fn selection_data(selection: Element) -> Vec<u8> {
    let mut data = Vec::new();
    data.put_u32(selection.choice("pane", PANES).unwrap_or(3));
    let active = cell(selection, "activeCell");
    data.put_u32(active.row);
    data.put_u32(active.column);
    let mut areas = ranges(selection, "sqref");
    if areas.is_empty() {
        areas.push(Range::cell(active));
    }
    let index = selection.number("activeCellId").unwrap_or(0_u32);
    data.put_u32(index.min(areas.len() as u32 - 1));
    data.put_ranges(&areas);
    data
}

pub fn read_defaults(mut input: Bytes, output: &mut String) -> Option<()> {
    let width = input.u32()?;
    let base = input.u16()?;
    let height = input.u16()?;
    let flags = input.u16()?;
    let [row_level, column_level] = input.array()?;
    let on = |bit: u16| flags >> bit & 1 != 0;
    let level = |level: u8| (level != 0).then_some(level);
    Tag::new("sheetFormatPr")
        .maybe("baseColWidth", (base != 8).then_some(base))
        .maybe(
            "defaultColWidth",
            (width != u32::MAX).then(|| number(f64::from(width) / 256.0)),
        )
        .with("defaultRowHeight", number(f64::from(height) / 20.0))
        .on("customHeight", on(0))
        .on("zeroHeight", on(1))
        .on("thickTop", on(2))
        .on("thickBottom", on(3))
        .maybe("outlineLevelRow", level(row_level))
        .maybe("outlineLevelCol", level(column_level))
        .empty(output);
    Some(())
}

pub fn put_defaults(sheet: Element, output: &mut Vec<u8>) {
    let Some(node) = sheet.child("sheetFormatPr") else {
        return;
    };
    let mut data = Vec::new();
    let width: Option<f64> = node.number("defaultColWidth");
    data.put_u32(width.map_or(u32::MAX, units));
    data.put_u16(node.number("baseColWidth").unwrap_or(8));
    let height: f64 = node.number("defaultRowHeight").unwrap_or(15.0);
    data.put_u16((height * 20.0).round().clamp(0.0, 8191.0) as u16);
    let flags = ["customHeight", "zeroHeight", "thickTop", "thickBottom"];
    data.put_u16(bits(&flags.map(|name| node.flag(name, false))) as u16);
    data.put_u8(node.number("outlineLevelRow").unwrap_or(0));
    data.put_u8(node.number("outlineLevelCol").unwrap_or(0));
    put(output, ids::SHEET_DEFAULTS, &data);
}

/// Ширина в 1/256 знака, не больше предела Excel.
fn units(width: f64) -> u32 {
    (width.clamp(0.0, 255.0) * 256.0).round() as u32
}

pub fn read_column(mut input: Bytes, output: &mut String) -> Option<()> {
    let (first, last) = (input.u32()?, input.u32()?);
    let width = input.u32()?;
    let style = input.u32()?;
    let flags = input.u16()?;
    let on = |bit: u16| flags >> bit & 1 != 0;
    let level = flags >> 8 & 7;
    Tag::new("col")
        .with("min", u64::from(first) + 1)
        .with("max", u64::from(last) + 1)
        .with("width", number(f64::from(width) / 256.0))
        .maybe("style", (style != 0).then_some(style))
        .on("hidden", on(0))
        .on("bestFit", on(2))
        .on("customWidth", on(1))
        .on("phonetic", on(3))
        .maybe("outlineLevel", (level != 0).then_some(level))
        .on("collapsed", on(12))
        .empty(output);
    Some(())
}

pub fn put_columns(sheet: Element, output: &mut Vec<u8>) {
    let Some(list) = sheet.child("cols") else {
        return;
    };
    put(output, ids::BEGIN_COLUMNS, &[]);
    for column in list.all("col") {
        let first: u32 = column.number("min").unwrap_or(1);
        let last: u32 = column.number("max").unwrap_or(first);
        let mut data = Vec::new();
        data.put_u32(first.clamp(1, 16_384) - 1);
        data.put_u32(last.clamp(first.clamp(1, 16_384), 16_384) - 1);
        data.put_u32(units(column.number("width").unwrap_or(9.14)));
        data.put_u32(column.number("style").unwrap_or(0));
        let flags = ["hidden", "customWidth", "bestFit", "phonetic"];
        let flags = bits(&flags.map(|name| column.flag(name, false)));
        let level = column.number("outlineLevel").unwrap_or(0_u32).min(7);
        let collapsed = u32::from(column.flag("collapsed", false));
        data.put_u16((flags | level << 8 | collapsed << 12) as u16);
        put(output, ids::COLUMN, &data);
    }
    put(output, ids::END_COLUMNS, &[]);
}
