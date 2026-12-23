//! Отличительные форматы правил: какие нужны и как они записаны.

use ro_codecs::xml::{XmlTree, escape_attribute};
use ro_sheets::{RuleFormat, Workbook};

use super::styles::{hex, side};
use crate::read::conditional::{self, Known};
use crate::read::related;
use crate::read::styles::{SIDES, read_differential};
use crate::{XlsxError, XlsxFile};

/// Форматы правил на изменившихся листах, без повторов.
pub(super) fn wanted<'a>(file: &XlsxFile, workbook: &'a Workbook) -> Vec<&'a RuleFormat> {
    let mut output: Vec<&RuleFormat> = Vec::new();
    for sheet in &file.sheets {
        let rules = workbook.rules(sheet.id);
        if !sheet.is_worksheet || rules == sheet.rules {
            continue;
        }
        let own = rules.iter().filter(|rule| rule.condition.has_format());
        for format in own.map(|rule| &rule.format) {
            if !format.is_empty() && !output.contains(&format) {
                output.push(format);
            }
        }
    }
    output
}

/// Правила листа вместе с их исходной записью.
pub(super) fn known(file: &XlsxFile, tree: &XmlTree) -> Result<Vec<Known>, XlsxError> {
    let theme = ro_drawing::Theme::read(&file.package, &file.main)?;
    let formats = match related(&file.package, &file.main, "styles")? {
        Some(tree) => read_differential(&tree, &theme),
        None => Vec::new(),
    };
    Ok(conditional::read(tree, &theme, &formats))
}

/// Запись `dxf`. Порядок элементов задан схемой.
pub(super) fn record(p: &str, format: &RuleFormat, number: Option<u32>) -> String {
    let mut font = String::new();
    let toggles = [
        ("b", format.bold),
        ("i", format.italic),
        ("strike", format.strike),
    ];
    for (name, value) in toggles {
        match value {
            Some(true) => font.push_str(&format!("<{p}{name}/>")),
            Some(false) => font.push_str(&format!("<{p}{name} val=\"0\"/>")),
            None => {}
        }
    }
    match format.underline {
        Some(true) => font.push_str(&format!("<{p}u/>")),
        Some(false) => font.push_str(&format!("<{p}u val=\"none\"/>")),
        None => {}
    }
    if let Some(color) = format.color {
        font.push_str(&format!("<{p}color rgb=\"{}\"/>", hex(color)));
    }
    let mut body = match font.is_empty() {
        true => String::new(),
        false => format!("<{p}font>{font}</{p}font>"),
    };
    if let (Some(id), Some(number)) = (number, &format.number) {
        let code = escape_attribute(number.code());
        body.push_str(&format!(
            "<{p}numFmt numFmtId=\"{id}\" formatCode=\"{code}\"/>"
        ));
    }
    if let Some(color) = format.fill {
        let color = hex(color);
        body.push_str(&format!(
            "<{p}fill><{p}patternFill><{p}bgColor rgb=\"{color}\"/></{p}patternFill></{p}fill>"
        ));
    }
    let sides = SIDES.iter().zip(format.borders);
    let sides: String = sides
        .filter(|(_, border)| border.is_some())
        .map(|(name, border)| side(p, name, border))
        .collect();
    if !sides.is_empty() {
        body.push_str(&format!("<{p}border>{sides}</{p}border>"));
    }
    format!("<{p}dxf>{body}</{p}dxf>")
}
