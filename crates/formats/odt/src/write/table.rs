//! Таблицы.

use ro_manuscript::{Align, Cell, Merge, Table, VerticalAlign};
use ro_odf::attribute;
use ro_odf::units::{hex, length};

use super::flow::Turn;
use super::{Writer, look};

impl Writer<'_> {
    pub(super) fn table(&mut self, table: &Table, turn: &Turn) {
        let whole: i32 = table
            .widths
            .iter()
            .fold(0, |sum, width| sum.saturating_add(*width));
        let align = match table.align {
            Some(Align::Center) => "center",
            Some(Align::End) => "right",
            _ => "left",
        };
        let mut body = String::from(" style:family=\"table\"");
        if let Some(master) = &turn.master {
            body += &attribute("style:master-page-name", master);
        }
        body += "><style:table-properties";
        body += &attribute("style:width", &length(whole.max(1)));
        body += &attribute("table:align", align);
        if align == "left" && table.indent != 0 {
            body += &attribute("fo:margin-left", &length(table.indent));
        }
        if let Some(number) = turn.number {
            body += &attribute("style:page-number", &number.to_string());
        }
        body += "/>";
        let style = self.automatic("Table", "style:style", &body);
        self.raw(&format!(
            "<table:table{}>",
            attribute("table:style-name", &style)
        ));
        for width in &table.widths {
            let body = format!(
                " style:family=\"table-column\"><style:table-column-properties{}/>",
                attribute("style:column-width", &length((*width).max(1)))
            );
            let style = self.automatic("Column", "style:style", &body);
            self.raw(&format!(
                "<table:table-column{}/>",
                attribute("table:style-name", &style)
            ));
        }
        // Повторяются только строки в начале таблицы.
        let headings = table.rows.iter().take_while(|row| row.is_heading).count();
        for index in 0..table.rows.len() {
            if index == 0 && headings > 0 {
                self.raw("<table:table-header-rows>");
            }
            self.row(table, index);
            if index + 1 == headings {
                self.raw("</table:table-header-rows>");
            }
        }
        self.raw("</table:table>");
    }

    fn row(&mut self, table: &Table, index: usize) {
        let row = &table.rows[index];
        let mut attributes = String::new();
        if let Some((height, is_exact)) = row.height {
            let name = match is_exact {
                true => "style:row-height",
                false => "style:min-row-height",
            };
            let body = format!(
                " style:family=\"table-row\"><style:table-row-properties{}/>",
                attribute(name, &length(height.max(1)))
            );
            let style = self.automatic("Row", "style:style", &body);
            attributes = attribute("table:style-name", &style);
        }
        self.raw(&format!("<table:table-row{attributes}>"));
        let mut column = 0;
        for cell in &row.cells {
            let columns = cell.columns.max(1);
            if cell.merge == Merge::Below {
                self.raw(&"<table:covered-table-cell/>".repeat(columns));
            } else {
                self.cell(table, cell, index, column);
                self.raw(&"<table:covered-table-cell/>".repeat(columns - 1));
            }
            column += columns;
        }
        // Строки OpenDocument обязаны занимать все столбцы.
        for _ in column..table.widths.len() {
            self.raw("<table:table-cell/>");
        }
        self.raw("</table:table-row>");
    }

    fn cell(&mut self, table: &Table, cell: &Cell, row: usize, column: usize) {
        let mut look = look::edges(&cell.edges, false);
        let margins = table.margins.unwrap_or([0, 108, 0, 108]);
        for (margin, side) in margins.into_iter().zip(["top", "right", "bottom", "left"]) {
            look += &attribute(&format!("fo:padding-{side}"), &length(margin.max(0)));
        }
        if let Some(fill) = cell.fill {
            look += &attribute("fo:background-color", &hex(fill));
        }
        look += match cell.align {
            VerticalAlign::Top => "",
            VerticalAlign::Center => " style:vertical-align=\"middle\"",
            VerticalAlign::Bottom => " style:vertical-align=\"bottom\"",
        };
        let body = format!(" style:family=\"table-cell\"><style:table-cell-properties{look}/>");
        let style = self.automatic("Cell", "style:style", &body);
        self.raw(&format!(
            "<table:table-cell{}",
            attribute("table:style-name", &style)
        ));
        if cell.columns > 1 {
            let columns = cell.columns.to_string();
            self.raw(&attribute("table:number-columns-spanned", &columns));
        }
        if cell.merge == Merge::Start {
            let rows = 1 + table.below(row, column);
            self.raw(&attribute("table:number-rows-spanned", &rows.to_string()));
        }
        self.raw(">");
        self.blocks(&cell.blocks, Turn::default());
        self.raw("</table:table-cell>");
    }
}
