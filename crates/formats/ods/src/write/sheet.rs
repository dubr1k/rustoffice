//! Лист: столбцы, строки и всё, что привязано к ячейкам.

use std::collections::{BTreeMap, HashMap};

use ro_calc::{Cell, MAX_COLUMNS, Range};
use ro_codecs::xml::escape_attribute;
use ro_i18n::Phrase;
use ro_ledger::{Columns, Row, Sheet};
use ro_odf::attribute;
use ro_odf::units::hex;
use ro_sheets::{LinkTarget, SheetVisibility};

use super::Writer;
use super::grid::{Cuts, Nest};
use super::look::size;
use crate::formula::address::{from_excel, range_text};

/// Высота строки и ширина столбца, когда их никто не задал.
const HEIGHT: f64 = 15.0;
const WIDTH: f64 = 48.0;

/// Записываемый лист.
pub(super) struct Page<'a> {
    pub index: usize,
    pub sheet: &'a Sheet,
    /// Имена правил проверки и их области.
    pub validations: Vec<(String, Vec<Range>)>,
    /// Рисунки и диаграммы по ячейке, в которой они стоят.
    pub objects: BTreeMap<Cell, String>,
    /// Адреса ссылок по ячейкам.
    pub links: HashMap<Cell, String>,
    pub comments: HashMap<Cell, String>,
}

impl Writer<'_> {
    pub(super) fn sheet(&mut self, index: usize) -> String {
        let ledger = self.ledger;
        let sheet = &ledger.sheets[index];
        let validations = self.checks(index);
        let (fixed, objects) = self.drawings(sheet);
        let mut page = Page {
            index,
            sheet,
            validations,
            objects,
            links: HashMap::new(),
            comments: HashMap::new(),
        };
        self.links(&mut page);
        self.comments(&mut page);
        let print = &sheet.extras.print;
        let mut style = format!(
            " style:master-page-name=\"{}\"><style:table-properties table:display=\"{}\"",
            self.master(index),
            sheet.visibility == SheetVisibility::Visible
        );
        style += match sheet.is_from_right {
            true => " style:writing-mode=\"rl-tb\"",
            false => " style:writing-mode=\"lr-tb\"",
        };
        if let Some(color) = sheet.tab {
            style += &attribute("tableooo:tab-color", &hex(color));
        }
        let style = self.style("ta", "table", &(style + "/>"));
        let mut output = format!(
            "<table:table{} table:style-name=\"{style}\"",
            attribute("table:name", &sheet.name)
        );
        if !print.areas.is_empty() {
            let areas = print
                .areas
                .iter()
                .map(|area| range_text(&sheet.name, *area));
            let areas: Vec<String> = areas.collect();
            output += &attribute("table:print-ranges", &areas.join(" "));
        }
        if let Some(protection) = &sheet.extras.protection {
            output += " table:protected=\"true\">";
            output += &crate::protection::write(protection);
        } else {
            output.push('>');
        }
        if !fixed.is_empty() {
            output += &format!("<table:shapes>{fixed}</table:shapes>");
        }
        output += &self.columns(sheet);
        output += &self.rows(&page);
        output += &self.rules(sheet);
        output += &self.names(Some(index));
        output + "</table:table>"
    }

    fn columns(&mut self, sheet: &Sheet) -> String {
        let print = &sheet.extras.print;
        let mut cuts = Cuts::default();
        for column in &sheet.columns {
            cuts.span(column.first, column.last);
        }
        if let Some((first, last)) = print.title_columns {
            cuts.span(first, last);
        }
        for column in &print.column_breaks {
            cuts.one(*column);
        }
        // Обычная ширина действует до края листа.
        cuts.span(0, MAX_COLUMNS - 1);
        let usual = sheet.default_width.unwrap_or(WIDTH);
        let mut output = String::new();
        let mut nest = Nest::new("column");
        for (first, last) in cuts.parts() {
            if first >= MAX_COLUMNS {
                break;
            }
            let mut known = sheet.columns.iter();
            let own = known.find(|own| (own.first..=own.last).contains(&first));
            let own = own.copied().unwrap_or(Columns {
                first,
                last,
                ..Columns::default()
            });
            let is_title = is_within(print.title_columns, first);
            nest.turn(&mut output, own.level, is_title, own.is_hidden);
            let width = own.width.unwrap_or(usual);
            let mut body = format!(
                "><style:table-column-properties style:column-width=\"{}\"",
                size(width)
            );
            if print.column_breaks.contains(&first) && first > 0 {
                body += " fo:break-before=\"page\"";
            }
            let style = self.style("co", "table-column", &(body + "/>"));
            output += &format!("<table:table-column table:style-name=\"{style}\"");
            if last > first {
                output += &format!(" table:number-columns-repeated=\"{}\"", last - first + 1);
            }
            if own.is_hidden {
                output += " table:visibility=\"collapse\"";
            }
            output += &format!(" table:default-cell-style-name=\"ce{}\"/>", own.look);
        }
        nest.finish(&mut output);
        output
    }

    fn rows(&mut self, page: &Page<'_>) -> String {
        let sheet = page.sheet;
        let print = &sheet.extras.print;
        let mut cuts = Cuts::default();
        // Хотя бы одна строка нужна и пустому листу.
        cuts.one(0);
        let mut last = None;
        for cell in sheet.cells.keys() {
            if last != Some(cell.row) {
                cuts.one(cell.row);
                last = Some(cell.row);
            }
        }
        for row in sheet.rows.keys() {
            cuts.one(*row);
        }
        for row in &print.row_breaks {
            cuts.one(*row);
        }
        if let Some((first, last)) = print.title_rows {
            cuts.span(first, last);
        }
        for range in &sheet.merged {
            cuts.one(range.start.row);
            cuts.span(range.start.row, range.end.row);
        }
        for range in page.validations.iter().flat_map(|(_, ranges)| ranges) {
            cuts.span(range.start.row, range.end.row);
        }
        for cell in page.objects.keys().chain(page.comments.keys()) {
            cuts.one(cell.row);
        }
        let mut output = String::new();
        let mut nest = Nest::new("row");
        for (first, last) in cuts.parts() {
            let own = sheet.rows.get(&first).copied().unwrap_or_default();
            let is_title = is_within(print.title_rows, first);
            nest.turn(&mut output, own.level, is_title, own.is_hidden);
            output += &self.row(page, (first, last), &own);
        }
        nest.finish(&mut output);
        output
    }

    fn row(&mut self, page: &Page<'_>, (first, last): (u32, u32), own: &Row) -> String {
        let sheet = page.sheet;
        let usual = sheet.default_height.unwrap_or(HEIGHT);
        let mut body = format!(
            "><style:table-row-properties style:row-height=\"{}\" style:use-optimal-row-height=\"{}\"",
            size(own.height.unwrap_or(usual)),
            own.height.is_none() && sheet.default_height.is_none()
        );
        if sheet.extras.print.row_breaks.contains(&first) && first > 0 {
            body += " fo:break-before=\"page\"";
        }
        let style = self.style("ro", "table-row", &(body + "/>"));
        let mut output = format!("<table:table-row table:style-name=\"{style}\"");
        if last > first {
            output += &format!(" table:number-rows-repeated=\"{}\"", last - first + 1);
        }
        if own.is_hidden {
            let is_filtered = sheet.extras.filter.as_ref();
            let is_filtered = is_filtered
                .is_some_and(|own| (own.range.start.row..=own.range.end.row).contains(&first));
            output += match is_filtered {
                true => " table:visibility=\"filter\"",
                false => " table:visibility=\"collapse\"",
            };
        }
        if let Some(look) = own.look {
            output += &format!(" table:default-cell-style-name=\"ce{look}\"");
        }
        output.push('>');
        output += &self.cells(page, first, own.look);
        output + "</table:table-row>"
    }

    fn links(&mut self, page: &mut Page<'_>) {
        for link in &page.sheet.extras.links {
            let address = match &link.target {
                LinkTarget::Address(address) | LinkTarget::Foreign(address) => address.clone(),
                LinkTarget::Place(place) => {
                    format!("#{}", from_excel(place).unwrap_or_else(|| place.clone()))
                }
            };
            let cells = page.sheet.cells.range(link.range.start..=link.range.end);
            let own = cells.filter(|(cell, entry)| {
                link.range.contains(**cell) && matches!(entry.value, ro_calc::Value::Text(_))
            });
            let own: Vec<Cell> = own.map(|(cell, _)| *cell).collect();
            if own.is_empty() {
                self.notice(Phrase::new(
                    "Ссылки остались только у ячеек с текстом",
                    "Only text cells keep their links",
                ));
            }
            for cell in own {
                page.links.insert(cell, escape_attribute(&address));
            }
        }
    }

    fn comments(&mut self, page: &mut Page<'_>) {
        for comment in &page.sheet.extras.comments {
            let thread = &comment.thread;
            let mut text = format!(
                "<office:annotation office:display=\"false\"><dc:creator>{}</dc:creator>",
                ro_codecs::xml::escape_text(&thread.remark.signature.author)
            );
            let created = thread.remark.signature.created.trim_end_matches('Z');
            if !created.is_empty() {
                text += &format!(
                    "<dc:date>{}</dc:date>",
                    ro_codecs::xml::escape_text(created)
                );
            }
            text += &super::cell::paragraphs(&thread.remark.text);
            for reply in &thread.replies {
                self.notice(Phrase::new(
                    "Ответы на примечания записаны внутри самих примечаний",
                    "Replies to comments are written inside the comments",
                ));
                let line = format!("{}: {}", reply.signature.author, reply.text);
                text += &super::cell::paragraphs(&line);
            }
            page.comments
                .insert(comment.cell, text + "</office:annotation>");
        }
    }
}

fn is_within(span: Option<(u32, u32)>, index: u32) -> bool {
    span.is_some_and(|(first, last)| (first..=last).contains(&index))
}
