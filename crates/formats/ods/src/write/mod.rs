//! Запись книги OpenDocument.

mod cell;
mod draw;
mod filter;
mod grid;
mod look;
mod page;
mod prepare;
mod rules;
mod sheet;
mod validation;

use std::collections::HashMap;

use ro_calc::Cell;
use ro_codecs::Limits;
use ro_i18n::Phrase;
use ro_ledger::Ledger;
use ro_odf::{Bundle, Family, OdfError, OdfFile, attribute, setting};
use ro_sheets::NumberFormat;

use crate::formula::address::sheet_text;
use crate::formula::write_name;
use crate::read;

struct Writer<'a> {
    ledger: &'a Ledger,
    /// Формулы в записи OpenFormula по листу и ячейке.
    formulas: HashMap<(usize, Cell), String>,
    /// Форматы оформлений: ими показаны числа в тексте ячеек.
    formats: Vec<NumberFormat>,
    bundle: Bundle,
    /// Автоматические стили содержимого и имена по их тексту.
    automatic: String,
    known: HashMap<String, String>,
    /// Общие стили условного форматирования.
    common: String,
    /// Стили страниц лежат в другой части.
    layouts: String,
    masters: String,
    fonts: Vec<String>,
    validations: String,
    validation_count: usize,
    notices: Vec<Phrase>,
}

/// Записывает книгу, читает её обратно и сверяет ячейки.
pub fn write(source: &Ledger, limits: &Limits) -> Result<(Vec<u8>, Vec<Phrase>), OdfError> {
    crate::protection::check(source)?;
    let (ledger, formulas, notices) = prepare::prepare(source);
    let formats = ledger.looks.iter();
    let mut writer = Writer {
        ledger: &ledger,
        formulas,
        formats: formats
            .map(|look| NumberFormat::new(&look.number))
            .collect(),
        bundle: Bundle::default(),
        automatic: String::new(),
        known: HashMap::new(),
        common: String::new(),
        layouts: String::new(),
        masters: String::new(),
        fonts: Vec::new(),
        validations: String::new(),
        validation_count: 0,
        notices,
    };
    writer.looks();
    let sheets = (0..ledger.sheets.len()).map(|index| writer.sheet(index));
    let sheets: String = sheets.collect();
    let names = writer.names(None);
    let filters = writer.filters();
    let settings = writer.view();
    writer.bundle.settings(&settings);
    let start = match ledger.is_1904 {
        true => "1904-01-01",
        false => "1899-12-30",
    };
    let iteration = ledger.iteration.map(|(count, delta)| {
        format!(
            "<table:iteration table:status=\"enable\" table:steps=\"{count}\" table:maximum-difference=\"{delta}\"/>"
        )
    });
    let iteration = iteration.unwrap_or_default();
    let fonts = writer.font_faces();
    let structure = match ledger.protection {
        Some(_) => " table:structure-protected=\"true\"",
        None => "",
    };
    let content = format!(
        "{fonts}<office:automatic-styles>{}</office:automatic-styles><office:body><office:spreadsheet{structure}>\
         <table:calculation-settings table:case-sensitive=\"false\" table:use-regular-expressions=\"false\" table:use-wildcards=\"true\">\
         <table:null-date table:date-value=\"{start}\"/>{iteration}</table:calculation-settings>{}{sheets}{names}{filters}\
         </office:spreadsheet></office:body>",
        writer.automatic,
        match writer.validations.is_empty() {
            true => String::new(),
            false => format!(
                "<table:content-validations>{}</table:content-validations>",
                writer.validations
            ),
        }
    );
    let styles = format!(
        "{fonts}<office:styles>{}</office:styles><office:automatic-styles>{}</office:automatic-styles>\
         <office:master-styles>{}</office:master-styles>",
        writer.common, writer.layouts, writer.masters
    );
    let bytes = writer
        .bundle
        .finish(Family::Table, &content, &styles, &ledger.properties)?;
    let (again, _) = read(&OdfFile::open(bytes.as_slice(), *limits)?)?;
    if !ledger.has_same_protection(&again) {
        return Err(OdfError::TableProtection);
    }
    if !ledger.has_same_content(&again) {
        return Err(OdfError::Unverified);
    }
    let mut notices = writer.notices;
    if !prepare::has_same_formats(&ledger, &again) {
        notices.push(Phrase::new(
            "Часть числовых форматов упрощена",
            "Some number formats were simplified",
        ));
    }
    Ok((bytes, notices))
}

impl Writer<'_> {
    fn notice(&mut self, notice: Phrase) {
        if !self.notices.contains(&notice) {
            self.notices.push(notice);
        }
    }

    /// Имя автоматического стиля с таким содержимым. `body` начинается с
    /// атрибутов после семейства.
    fn style(&mut self, start: &str, family: &str, body: &str) -> String {
        let key = format!("{family}{body}");
        if let Some(name) = self.known.get(&key) {
            return name.clone();
        }
        let name = format!("{start}{}", self.known.len() + 1);
        self.automatic += &format!(
            "<style:style style:name=\"{name}\" style:family=\"{family}\"{body}</style:style>"
        );
        self.known.insert(key, name.clone());
        name
    }

    /// Имена книги или листа.
    fn names(&mut self, sheet: Option<usize>) -> String {
        let ledger = self.ledger;
        let first = sheet.and_then(|index| ledger.sheets.get(index));
        let first = first.or_else(|| ledger.sheets.first());
        let Some(first) = first else {
            return String::new();
        };
        let base = format!("${}.$A$1", sheet_text(&first.name));
        let mut output = String::new();
        for name in ledger.names.iter().filter(|name| name.sheet == sheet) {
            // Служебные имена Excel описывают печать и отбор.
            if name.name.to_ascii_lowercase().starts_with("_xlnm") {
                continue;
            }
            let Some((is_range, text)) = write_name(&name.formula) else {
                self.notice(Phrase::new(
                    "Часть имён не перенесена: в OpenDocument таких формул нет",
                    "Some names were not carried over: OpenDocument has no such formulas",
                ));
                continue;
            };
            let (element, place) = match is_range {
                true => ("named-range", "table:cell-range-address"),
                false => ("named-expression", "table:expression"),
            };
            output += &format!(
                "<table:{element}{}{}{}/>",
                attribute("table:name", &name.name),
                attribute("table:base-cell-address", &base),
                attribute(place, &text)
            );
        }
        match output.is_empty() {
            true => output,
            false => format!("<table:named-expressions>{output}</table:named-expressions>"),
        }
    }

    fn font_faces(&self) -> String {
        let mut output = String::from("<office:font-face-decls>");
        for font in &self.fonts {
            // Имя с пробелом внутри берётся в кавычки, как в CSS.
            let family = match font.contains(' ') {
                true => format!("'{font}'"),
                false => font.clone(),
            };
            output += &format!(
                "<style:font-face{}{}/>",
                attribute("style:name", font),
                attribute("svg:font-family", &family)
            );
        }
        output + "</office:font-face-decls>"
    }

    /// Открытый лист, закреплённые области, масштаб и сетка.
    fn view(&self) -> String {
        let mut sheets = String::new();
        for sheet in &self.ledger.sheets {
            let mut items = String::new();
            let (row, column) = (sheet.frozen.row, sheet.frozen.column);
            for (axis, place) in [("Horizontal", column), ("Vertical", row)] {
                let mode = if place > 0 { "2" } else { "0" };
                items += &setting(&format!("{axis}SplitMode"), "short", mode);
                items += &setting(&format!("{axis}SplitPosition"), "int", &place.to_string());
            }
            let pane = match (row > 0, column > 0) {
                (false, false) | (false, true) => "2",
                _ => "3",
            };
            items += &setting("ActiveSplitRange", "short", pane);
            items += &setting("PositionLeft", "int", "0");
            items += &setting("PositionRight", "int", &column.to_string());
            items += &setting("PositionTop", "int", "0");
            items += &setting("PositionBottom", "int", &row.to_string());
            let zoom = sheet.zoom.unwrap_or(100);
            items += &setting("ZoomType", "short", "0");
            items += &setting("ZoomValue", "int", &zoom.to_string());
            items += &setting("ShowGrid", "boolean", &(!sheet.hides_grid).to_string());
            sheets += &format!(
                "<config:config-item-map-entry{}>{items}</config:config-item-map-entry>",
                attribute("config:name", &sheet.name)
            );
        }
        let active = self.ledger.sheets.get(self.ledger.active);
        let active = active.map_or("", |sheet| sheet.name.as_str());
        format!(
            "<config:config-item-set config:name=\"ooo:view-settings\">\
             <config:config-item-map-indexed config:name=\"Views\"><config:config-item-map-entry>{}{}\
             <config:config-item-map-named config:name=\"Tables\">{sheets}</config:config-item-map-named>\
             </config:config-item-map-entry></config:config-item-map-indexed></config:config-item-set>",
            setting("ViewId", "string", "view1"),
            setting("ActiveTable", "string", active)
        )
    }
}
