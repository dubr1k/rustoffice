//! Таблица слайда. Стиль таблицы PowerPoint записывается прямо в ячейки.

use ro_odf::units::hex;
use ro_slides::shapes::{Dash, Line};
use ro_slides::{EMU_PER_POINT, LevelStyle, Table, resolve_levels};

use super::Writer;
use super::look::anchor;
use crate::units::length;

impl Writer<'_> {
    pub(super) fn table(&mut self, table: &Table) -> String {
        let deck = self.deck;
        let style = deck
            .table_styles
            .iter()
            .find(|style| style.id == table.style);
        let base = deck
            .masters
            .first()
            .map(|master| resolve_levels(&master.other));
        let base = base.unwrap_or_default();
        let mut output = String::from("<table:table>");
        for width in &table.widths {
            let body = format!(
                "><style:table-column-properties style:column-width=\"{}\"/>",
                length(*width)
            );
            let name = self.style("co", "table-column", &body);
            output += &format!("<table:table-column table:style-name=\"{name}\"/>");
        }
        for (row, own) in table.rows.iter().enumerate() {
            let body = format!(
                "><style:table-row-properties style:row-height=\"{}\"/>",
                length(own.height)
            );
            let name = self.style("ro", "table-row", &body);
            output += &format!("<table:table-row table:style-name=\"{name}\">");
            for (column, cell) in own.cells.iter().enumerate() {
                if cell.is_covered {
                    output += "<table:covered-table-cell/>";
                    continue;
                }
                let look = table.look(style, row, column);
                let [left, top, right, bottom] = cell.insets.map(length);
                let fill = self.fill(&look.fill);
                let edges = ["left", "top", "right", "bottom"].iter().zip(&look.borders);
                let edges: String = edges
                    .map(|(side, line)| {
                        format!(" fo:border-{side}=\"{}\"", self.edge(line.as_ref()))
                    })
                    .collect();
                let body = format!(
                    "><loext:graphic-properties{fill} draw:textarea-vertical-align=\"{}\" fo:padding-left=\"{left}\" \
                     fo:padding-top=\"{top}\" fo:padding-right=\"{right}\" fo:padding-bottom=\"{bottom}\"/>\
                     <style:paragraph-properties{edges}/>",
                    anchor(cell.anchor)
                );
                let name = self.style("ce", "table-cell", &body);
                output += &format!("<table:table-cell table:style-name=\"{name}\"");
                if cell.span != (1, 1) {
                    output += &format!(
                        " table:number-columns-spanned=\"{}\" table:number-rows-spanned=\"{}\"",
                        cell.span.0.max(1),
                        cell.span.1.max(1)
                    );
                }
                let levels: Vec<LevelStyle> = base
                    .iter()
                    .map(|level| LevelStyle {
                        style: look.style.over(&level.style),
                        ..level.clone()
                    })
                    .collect();
                let text = self.paragraphs(&cell.text, &levels);
                output += &format!(">{text}</table:table-cell>");
            }
            output += "</table:table-row>";
        }
        output + "</table:table>"
    }

    fn edge(&self, line: Option<&Line>) -> String {
        let own = line.and_then(|line| Some((line, line.fill.color()?)));
        let Some((line, color)) = own else {
            return "none".to_owned();
        };
        let width = line.width as f64 / EMU_PER_POINT as f64;
        let stroke = match line.dash {
            Dash::Solid => "solid",
            Dash::Dot | Dash::SystemDot => "dotted",
            _ => "dashed",
        };
        format!("{width}pt {stroke} {}", hex(color.opaque(&self.theme)))
    }
}
