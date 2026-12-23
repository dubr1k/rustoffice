//! Таблицы. Вложенные записываются отдельными словами, старые программы их
//! пропускают.

use ro_manuscript::{Align, Cell, Merge, Row, Table, VerticalAlign};

use super::Writer;

impl Writer<'_> {
    pub(super) fn table(&mut self, table: &Table, level: usize) {
        for row in table.rows.iter().filter(|row| !row.cells.is_empty()) {
            let is_nested = level > 1;
            if !is_nested {
                self.row(table, row);
            }
            let end = if is_nested { "\\nestcell" } else { "\\cell" };
            for cell in &row.cells {
                self.blocks(&cell.blocks, level, end);
            }
            if is_nested {
                self.raw("{\\*\\nesttableprops");
                self.row(table, row);
                self.raw("\\nestrow}{\\nonesttables\\par}\n");
            } else {
                self.row(table, row);
                self.raw("\\row\n");
            }
        }
    }

    fn row(&mut self, table: &Table, row: &Row) {
        self.raw("\\trowd");
        self.word("trleft", table.indent);
        if let Some([top, right, bottom, left]) = table.margins {
            self.word("trgaph", (left + right) / 2);
            for (side, value) in [("t", top), ("r", right), ("b", bottom), ("l", left)] {
                self.word(&format!("trpadd{side}"), value);
                self.word(&format!("trpaddf{side}"), 3);
            }
        } else {
            self.raw("\\trgaph108");
        }
        self.raw(match table.align {
            Some(Align::Center) => "\\trqc",
            Some(Align::End) => "\\trqr",
            _ => "",
        });
        if let Some((height, is_exact)) = row.height {
            self.word("trrh", if is_exact { -height } else { height });
        }
        if row.is_heading {
            self.raw("\\trhdr");
        }
        let mut column = 0;
        for cell in &row.cells {
            column += cell.columns.max(1);
            self.cell(cell);
            let known = table.widths.iter().take(column).sum::<i32>();
            // Ячейки за пределами сетки получают обычную ширину.
            let extra = column.saturating_sub(table.widths.len()) as i32 * 1440;
            self.word("cellx", table.indent + known + extra);
        }
    }

    fn cell(&mut self, cell: &Cell) {
        self.raw(match cell.merge {
            Merge::None => "",
            Merge::Start => "\\clvmgf",
            Merge::Below => "\\clvmrg",
        });
        self.raw(match cell.align {
            VerticalAlign::Top => "\\clvertalt",
            VerticalAlign::Center => "\\clvertalc",
            VerticalAlign::Bottom => "\\clvertalb",
        });
        for (side, word) in ["clbrdrt", "clbrdrr", "clbrdrb", "clbrdrl"]
            .iter()
            .enumerate()
        {
            if let Some(edge) = cell.edges[side] {
                self.edge(word, &edge);
            }
        }
        if let Some(fill) = cell.fill {
            let fill = self.color(fill);
            self.word("clcbpat", fill);
        }
    }
}
