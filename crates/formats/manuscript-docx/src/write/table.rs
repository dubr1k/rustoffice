//! Таблицы.

use ro_manuscript::{Align, Cell, Merge, Row, Table, VerticalAlign};

use super::body::Writer;
use super::look;

impl Writer<'_> {
    pub(super) fn table(&mut self, table: &Table) {
        // Word не открывает таблицу без строк и строку без ячеек.
        let rows: Vec<&Row> = table
            .rows
            .iter()
            .filter(|row| !row.cells.is_empty())
            .collect();
        if rows.is_empty() {
            return;
        }
        let used = rows.iter().map(|row| width(row)).max().unwrap_or(1);
        let mut widths: Vec<i32> = table
            .widths
            .iter()
            .map(|one| (*one).clamp(1, 31_680))
            .collect();
        widths.resize(used.max(widths.len()), 1000);
        self.raw("<w:tbl><w:tblPr><w:tblW w:w=\"0\" w:type=\"auto\"/>");
        if let Some(align) = table.align.filter(|align| *align != Align::Justify) {
            self.raw(&format!("<w:jc w:val=\"{}\"/>", look::align(align)));
        }
        if table.indent != 0 {
            let indent = look::length(table.indent);
            self.raw(&format!("<w:tblInd w:w=\"{indent}\" w:type=\"dxa\"/>"));
        }
        self.raw("<w:tblLayout w:type=\"fixed\"/>");
        if let Some(margins) = table.margins {
            self.margins("tblCellMar", margins.map(Some));
        }
        self.raw("</w:tblPr><w:tblGrid>");
        for width in &widths {
            self.raw(&format!("<w:gridCol w:w=\"{width}\"/>"));
        }
        self.raw("</w:tblGrid>");
        for row in rows {
            self.row(row, &widths);
        }
        self.raw("</w:tbl>");
    }

    fn row(&mut self, row: &Row, widths: &[i32]) {
        self.raw("<w:tr>");
        let mut properties = String::new();
        if let Some((height, is_exact)) = row.height {
            let rule = if is_exact { "exact" } else { "atLeast" };
            let height = look::length(height).max(0);
            properties += &format!("<w:trHeight w:val=\"{height}\" w:hRule=\"{rule}\"/>");
        }
        if row.is_heading {
            properties += "<w:tblHeader/>";
        }
        if !properties.is_empty() {
            self.raw(&format!("<w:trPr>{properties}</w:trPr>"));
        }
        let mut column = 0;
        for cell in &row.cells {
            let span = cell.columns.max(1);
            let end = (column + span).min(widths.len());
            let width: i32 = widths[column.min(end)..end].iter().sum();
            self.cell(cell, span, width);
            column += span;
        }
        self.raw("</w:tr>");
    }

    fn cell(&mut self, cell: &Cell, span: usize, width: i32) {
        self.raw(&format!(
            "<w:tc><w:tcPr><w:tcW w:w=\"{width}\" w:type=\"dxa\"/>"
        ));
        if span > 1 {
            self.raw(&format!("<w:gridSpan w:val=\"{span}\"/>"));
        }
        match cell.merge {
            Merge::None => {}
            Merge::Start => self.raw("<w:vMerge w:val=\"restart\"/>"),
            Merge::Below => self.raw("<w:vMerge/>"),
        }
        let edges = look::edges(&cell.edges);
        if !edges.is_empty() {
            self.raw(&format!("<w:tcBorders>{edges}</w:tcBorders>"));
        }
        if let Some(fill) = cell.fill {
            self.raw(&look::shade(fill));
        }
        if cell.margins.iter().any(Option::is_some) {
            self.margins("tcMar", cell.margins);
        }
        match cell.align {
            VerticalAlign::Top => {}
            VerticalAlign::Center => self.raw("<w:vAlign w:val=\"center\"/>"),
            VerticalAlign::Bottom => self.raw("<w:vAlign w:val=\"bottom\"/>"),
        }
        self.raw("</w:tcPr>");
        self.inside(&cell.blocks);
        self.raw("</w:tc>");
    }

    fn margins(&mut self, tag: &str, [top, right, bottom, left]: [Option<i32>; 4]) {
        self.raw(&format!("<w:{tag}>"));
        for (name, value) in [
            ("top", top),
            ("left", left),
            ("bottom", bottom),
            ("right", right),
        ] {
            if let Some(value) = value {
                let value = look::length(value).max(0);
                self.raw(&format!("<w:{name} w:w=\"{value}\" w:type=\"dxa\"/>"));
            }
        }
        self.raw(&format!("</w:{tag}>"));
    }
}

fn width(row: &Row) -> usize {
    row.cells.iter().map(|cell| cell.columns.max(1)).sum()
}
