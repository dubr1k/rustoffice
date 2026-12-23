//! Таблица страницы из строк документа.

use ro_manuscript::{Align, Merge, Table, VerticalAlign};

use super::markup::Writer;
use super::sheet;

impl Writer<'_> {
    pub(super) fn table(&mut self, table: &Table) {
        let margin = match table.align {
            Some(Align::Center) => "margin-left:auto;margin-right:auto;",
            Some(Align::End) => "margin-left:auto;",
            _ => "",
        };
        self.raw(&format!("<table style=\"{margin}\"><colgroup>"));
        for width in &table.widths {
            let width = f64::from((*width).max(1)) / 20.0;
            self.raw(&format!("<col style=\"width:{width:.1}pt\">"));
        }
        self.raw("</colgroup>");
        for (index, row) in table.rows.iter().enumerate() {
            self.raw("<tr>");
            let mut column = 0;
            for cell in &row.cells {
                let place = column;
                column += cell.columns.max(1);
                if cell.merge == Merge::Below {
                    continue;
                }
                let height = match cell.merge {
                    Merge::Start => 1 + table.below(index, place),
                    _ => 1,
                };
                let tag = if row.is_heading { "th" } else { "td" };
                self.raw(&format!("<{tag}"));
                if cell.columns > 1 {
                    self.raw(&format!(" colspan=\"{}\"", cell.columns));
                }
                if height > 1 {
                    self.raw(&format!(" rowspan=\"{height}\""));
                }
                let mut css = sheet::edges(&cell.edges, false);
                if let Some(fill) = cell.fill {
                    css += &format!("background-color:{};", sheet::hex(fill));
                }
                css += match cell.align {
                    VerticalAlign::Top => "",
                    VerticalAlign::Center => "vertical-align:middle;",
                    VerticalAlign::Bottom => "vertical-align:bottom;",
                };
                if !css.is_empty() {
                    self.raw(&format!(" style=\"{css}\""));
                }
                self.raw(">");
                self.blocks(&cell.blocks);
                self.raw(&format!("</{tag}>"));
            }
            self.raw("</tr>\n");
        }
        self.raw("</table>\n");
    }
}
