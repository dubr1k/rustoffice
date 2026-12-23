//! Лист с ячейками.

use ro_calc::{Cell, Range};
use ro_codecs::xml::XmlTree;

use crate::lost::{Loss, Lost};
use crate::record::{PutFields, put};
use crate::registry::Links;
use crate::styles::Styles;
use crate::view::ranges;
use crate::write::cells::Cells;
use crate::xml::Element;
use crate::{filter, ids, page, protection, rules, validation, view};

/// Книга, в которую добавляется лист.
pub struct Target<'a> {
    pub links: &'a mut Links,
    pub styles: &'a mut Styles,
    pub strings: &'a [String],
    pub dynamic: &'a [bool],
    pub lost: &'a mut Lost,
    pub has_dynamic: &'a mut bool,
}

pub fn data(tree: &XmlTree, index: usize, target: &mut Target) -> Vec<u8> {
    let sheet = Element::root(tree);
    let mut output = Vec::new();
    put(&mut output, ids::BEGIN_SHEET, &[]);
    view::put_properties(sheet, &mut output);
    let used = sheet.child("dimension").map(|node| ranges(node, "ref"));
    let used = used.and_then(|ranges| ranges.first().copied());
    let mut dimension = Vec::new();
    dimension.put_range(used.unwrap_or(Range::cell(Cell::new(0, 0))));
    put(&mut output, ids::DIMENSION, &dimension);
    view::put_views(sheet, &mut output);
    view::put_defaults(sheet, &mut output);
    view::put_columns(sheet, &mut output);
    let mut cells = Cells::new(
        target.links,
        target.styles,
        target.strings,
        target.dynamic,
        index,
        target.lost,
    );
    match sheet.child("sheetData") {
        Some(data) => cells.write(data, &mut output),
        None => {
            put(&mut output, ids::BEGIN_CELLS, &[]);
            put(&mut output, ids::END_CELLS, &[]);
        }
    }
    *target.has_dynamic |= cells.has_dynamic;
    if sheet
        .child("sheetCalcPr")
        .is_some_and(|node| node.flag("fullCalcOnLoad", false))
    {
        put(&mut output, ids::SHEET_CALCULATION, &[1]);
    }
    protection::put_sheet(sheet, &mut output);
    protection::put_ranges(sheet, &mut output);
    filter::put_all(sheet, &mut output);
    put_merges(sheet, &mut output);
    target.links.sheet = Some(index);
    target.links.cell = None;
    rules::put_all(sheet, target.links, target.lost, &mut output);
    let validations = validation::encode_all(tree, target.links, target.lost);
    validations.put_plain(&mut output);
    put_links(sheet, &mut output);
    page::put_options(sheet, &mut output);
    page::put_margins(sheet, &mut output);
    page::put_setup(sheet, &mut output);
    page::put_header(sheet, &mut output);
    page::put_breaks(sheet, &mut output);
    put_parts(sheet, &mut output);
    validations.put_future(&mut output);
    put(&mut output, ids::END_SHEET, &[]);
    note(tree, target.lost);
    output
}

fn put_merges(sheet: Element, output: &mut Vec<u8>) {
    let list = sheet.child("mergeCells");
    let areas: Vec<Range> = list
        .into_iter()
        .flat_map(|list| list.all("mergeCell"))
        .filter_map(|node| ranges(node, "ref").first().copied())
        .collect();
    if areas.is_empty() {
        return;
    }
    put(
        output,
        ids::BEGIN_MERGES,
        &(areas.len() as u32).to_le_bytes(),
    );
    for area in areas {
        let mut data = Vec::new();
        data.put_range(area);
        put(output, ids::MERGE, &data);
    }
    put(output, ids::END_MERGES, &[]);
}

fn put_links(sheet: Element, output: &mut Vec<u8>) {
    let list = sheet.child("hyperlinks");
    for link in list.into_iter().flat_map(|list| list.all("hyperlink")) {
        let Some(range) = ranges(link, "ref").first().copied() else {
            continue;
        };
        let mut data = Vec::new();
        data.put_range(range);
        data.put_string(&link.relation().unwrap_or_default());
        for name in ["location", "tooltip", "display"] {
            data.put_string(&link.attribute(name).unwrap_or_default());
        }
        put(output, ids::HYPERLINK, &data);
    }
}

/// Рисунки, примечания, фон и таблицы: записывается только связь.
fn put_parts(sheet: Element, output: &mut Vec<u8>) {
    put_drawings(sheet, output);
    let list = sheet.child("tableParts");
    let tables: Vec<String> = list
        .into_iter()
        .flat_map(|list| list.all("tablePart"))
        .filter_map(Element::relation)
        .collect();
    if tables.is_empty() {
        return;
    }
    put(
        output,
        ids::BEGIN_TABLE_PARTS,
        &(tables.len() as u32).to_le_bytes(),
    );
    for id in tables {
        let mut data = Vec::new();
        data.put_string(&id);
        put(output, ids::TABLE_PART, &data);
    }
    put(output, ids::END_TABLE_PARTS, &[]);
}

pub fn put_drawings(sheet: Element, output: &mut Vec<u8>) {
    for (name, id) in [
        ("drawing", ids::DRAWING),
        ("legacyDrawing", ids::LEGACY_DRAWING),
        ("legacyDrawingHF", ids::LEGACY_HEADER_DRAWING),
        ("picture", ids::BACKGROUND),
    ] {
        if let Some(relation) = sheet.child(name).and_then(Element::relation) {
            let mut data = Vec::new();
            data.put_string(&relation);
            put(output, id, &data);
        }
    }
}

/// Отмечает то, для чего у программы нет двоичной записи.
fn note(tree: &XmlTree, lost: &mut Lost) {
    for node in tree.descendants(tree.root()) {
        let loss = match tree.local_name(node) {
            "sparklineGroup" => Loss::Sparkline,
            "cfRule" if tree.namespace(node) != ro_opc::ns::SHEET => Loss::RuleDetail,
            "oleObject" | "control" => Loss::Control,
            "scenario" => Loss::Scenario,
            "customSheetView" => Loss::CustomView,
            _ => continue,
        };
        lost.add(loss);
    }
}
