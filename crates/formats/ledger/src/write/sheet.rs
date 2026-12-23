//! Лист: ячейки, размеры и вид.

use std::collections::BTreeSet;

use ro_calc::{Cell, Formula, FormulaKind, Range, Value};
use ro_codecs::xml::{escape_attribute, escape_text};
use ro_xlsx::text::encode;
use ro_xlsx::units::width_characters;

use super::styles::{font, hex};
use super::{MAIN, Strings};
use crate::{Entry, Ledger, Row, Sheet};

pub(super) fn sheet(
    ledger: &Ledger,
    sheet: &Sheet,
    is_active: bool,
    strings: &mut Strings,
) -> String {
    let digit = ledger.digit();
    let mut output = format!("<worksheet {MAIN}>");
    if sheet.tab.is_some() || sheet.code_name.is_some() {
        output += "<sheetPr";
        if let Some(name) = &sheet.code_name {
            output += &format!(" codeName=\"{}\"", escape_attribute(name));
        }
        output += ">";
        if let Some(color) = sheet.tab {
            output += &format!("<tabColor rgb=\"{}\"/>", hex(color));
        }
        output += "</sheetPr>";
    }
    output += &view(sheet, is_active);
    let height = sheet.default_height.unwrap_or(15.0);
    output += &format!("<sheetFormatPr defaultRowHeight=\"{height}\"");
    if sheet.default_height.is_some() {
        output += " customHeight=\"1\"";
    }
    if let Some(width) = sheet.default_width {
        output += &format!(" defaultColWidth=\"{}\"", width_characters(width, digit));
    }
    let deepest = |levels: &mut dyn Iterator<Item = u8>| levels.max().unwrap_or(0).min(7);
    let rows = deepest(&mut sheet.rows.values().map(|row| row.level));
    let columns = deepest(&mut sheet.columns.iter().map(|column| column.level));
    for (name, level) in [("outlineLevelRow", rows), ("outlineLevelCol", columns)] {
        if level > 0 {
            output += &format!(" {name}=\"{level}\"");
        }
    }
    output += "/>";
    output += &self::columns(sheet, digit);
    output += "<sheetData>";
    output += &data(ledger, sheet, strings);
    output += "</sheetData>";
    if !sheet.merged.is_empty() {
        output += "<mergeCells>";
        for range in &sheet.merged {
            output += &format!("<mergeCell ref=\"{range}\"/>");
        }
        output += "</mergeCells>";
    }
    output + "</worksheet>"
}

fn view(sheet: &Sheet, is_active: bool) -> String {
    let mut output = String::from("<sheetViews><sheetView");
    if sheet.hides_grid {
        output += " showGridLines=\"0\"";
    }
    if sheet.is_from_right {
        output += " rightToLeft=\"1\"";
    }
    if is_active {
        output += " tabSelected=\"1\"";
    }
    if let Some(zoom) = sheet.zoom {
        output += &format!(
            " zoomScale=\"{0}\" zoomScaleNormal=\"{0}\"",
            zoom.clamp(10, 400)
        );
    }
    output += " workbookViewId=\"0\"";
    let frozen = sheet.frozen;
    if frozen == Cell::default() {
        return output + "/></sheetViews>";
    }
    output += "><pane";
    if frozen.column > 0 {
        output += &format!(" xSplit=\"{}\"", frozen.column);
    }
    if frozen.row > 0 {
        output += &format!(" ySplit=\"{}\"", frozen.row);
    }
    let pane = match (frozen.row > 0, frozen.column > 0) {
        (true, true) => "bottomRight",
        (true, false) => "bottomLeft",
        _ => "topRight",
    };
    output
        + &format!(
            " topLeftCell=\"{frozen}\" activePane=\"{pane}\" state=\"frozen\"/><selection pane=\"{pane}\"/></sheetView></sheetViews>"
        )
}

fn columns(sheet: &Sheet, digit: f64) -> String {
    let mut output = String::new();
    for column in &sheet.columns {
        let width = column.width.or(sheet.default_width).unwrap_or(48.0);
        output += &format!(
            "<col min=\"{}\" max=\"{}\" width=\"{}\"",
            column.first + 1,
            column.last + 1,
            width_characters(width, digit).min(255.0)
        );
        if column.look != 0 {
            output += &format!(" style=\"{}\"", column.look);
        }
        output += if column.is_hidden {
            " hidden=\"1\""
        } else {
            ""
        };
        if column.width.is_some() {
            output += " customWidth=\"1\"";
        }
        if column.level > 0 {
            output += &format!(" outlineLevel=\"{}\"", column.level.min(7));
        }
        output += if column.is_collapsed {
            " collapsed=\"1\"/>"
        } else {
            "/>"
        };
    }
    match output.is_empty() {
        true => output,
        false => format!("<cols>{output}</cols>"),
    }
}

fn data(ledger: &Ledger, sheet: &Sheet, strings: &mut Strings) -> String {
    let own = sheet.cells.keys().map(|cell| cell.row);
    let numbers: BTreeSet<u32> = own.chain(sheet.rows.keys().copied()).collect();
    let mut output = String::new();
    for number in numbers {
        let row = sheet.rows.get(&number).copied().unwrap_or_default();
        output += &head(number, &row);
        let cells = sheet
            .cells
            .range(Cell::new(number, 0)..=Cell::new(number, u32::MAX));
        for (cell, entry) in cells {
            output += &self::cell(ledger, *cell, entry, strings);
        }
        output += "</row>";
    }
    output
}

fn head(number: u32, row: &Row) -> String {
    let mut output = format!("<row r=\"{}\"", number + 1);
    if let Some(look) = row.look {
        output += &format!(" s=\"{look}\" customFormat=\"1\"");
    }
    if let Some(height) = row.height {
        output += &format!(" ht=\"{}\" customHeight=\"1\"", height.clamp(0.0, 409.5));
    }
    output += if row.is_hidden { " hidden=\"1\"" } else { "" };
    if row.level > 0 {
        output += &format!(" outlineLevel=\"{}\"", row.level.min(7));
    }
    output
        + if row.is_collapsed {
            " collapsed=\"1\">"
        } else {
            ">"
        }
}

fn cell(ledger: &Ledger, cell: Cell, entry: &Entry, strings: &mut Strings) -> String {
    let formula = entry.formula.as_ref();
    let formula = formula.map_or_else(String::new, |formula| element(formula, cell));
    let is_formula = !formula.is_empty();
    let (kind, body) = match &entry.value {
        Value::Number(number) => ("", format!("<v>{number}</v>")),
        Value::Bool(flag) => (" t=\"b\"", format!("<v>{}</v>", u8::from(*flag))),
        Value::Error(kind) => (" t=\"e\"", format!("<v>{}</v>", kind.code())),
        Value::Text(text) if is_formula => (
            " t=\"str\"",
            format!("<v xml:space=\"preserve\">{}</v>", encode(text)),
        ),
        Value::Text(text) => {
            let index = strings.add(string(ledger, entry, text));
            (" t=\"s\"", format!("<v>{index}</v>"))
        }
        _ => ("", String::new()),
    };
    let look = match entry.look {
        0 => String::new(),
        look => format!(" s=\"{look}\""),
    };
    match is_formula || !body.is_empty() {
        true => format!("<c r=\"{cell}\"{look}{kind}>{formula}{body}</c>"),
        false => format!("<c r=\"{cell}\"{look}/>"),
    }
}

/// Общая строка: простая или с оформлением частей.
fn string(ledger: &Ledger, entry: &Entry, text: &str) -> String {
    let plain = |text: &str| format!("<t xml:space=\"preserve\">{}</t>", encode(text));
    let is_rich = entry.runs.iter().any(|run| run.font.is_some());
    if !is_rich {
        return format!("<si>{}</si>", plain(text));
    }
    let base = ledger.looks.get(entry.look).map(|look| &look.font);
    let runs = entry.runs.iter().enumerate().map(|(index, run)| {
        // У первого куска Excel разрешает не указывать шрифт, у остальных
        // отсутствие значит шрифт ячейки.
        let own = run.font.as_ref().or(base.filter(|_| index > 0));
        let look = own.map(|own| font(own, "rPr", "rFont"));
        format!("<r>{}{}</r>", look.unwrap_or_default(), plain(&run.text))
    });
    format!("<si>{}</si>", runs.collect::<String>())
}

fn element(formula: &Formula, cell: Cell) -> String {
    let text = escape_text(&formula.for_file());
    match formula.kind {
        FormulaKind::Array { rows, columns } => {
            let end = Cell::new(cell.row + rows.max(1) - 1, cell.column + columns.max(1) - 1);
            format!(
                "<f t=\"array\" ref=\"{}\">{text}</f>",
                Range::new(cell, end)
            )
        }
        FormulaKind::Legacy | FormulaKind::Dynamic => format!("<f>{text}</f>"),
    }
}
