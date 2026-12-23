//! Слова, которые описывают строки таблиц.

use ro_manuscript::{Align, Merge, RowPlan, VerticalAlign};

use super::Reader;

/// Что описывают слова линий.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Side {
    Paragraph(usize),
    Box,
    Cell(usize),
    /// Последние две стороны — между строками и столбцами.
    Row(usize),
    Nowhere,
}

impl Reader {
    pub(super) fn table_word(&mut self, word: &str, value: Option<i32>) -> bool {
        let number = value.unwrap_or_default();
        let fill = self.sheet.color(value);
        let row = &mut self.rows[usize::from(self.state.is_nested)];
        let side = match word {
            "clbrdrt" => Side::Cell(0),
            "clbrdrr" => Side::Cell(1),
            "clbrdrb" => Side::Cell(2),
            "clbrdrl" => Side::Cell(3),
            "trbrdrt" => Side::Row(0),
            "trbrdrr" => Side::Row(1),
            "trbrdrb" => Side::Row(2),
            "trbrdrl" => Side::Row(3),
            "trbrdrh" => Side::Row(4),
            "trbrdrv" => Side::Row(5),
            "cldglu" | "cldgll" => Side::Nowhere,
            _ => {
                match word {
                    "trowd" => *row = RowPlan::default(),
                    "trleft" => row.left = number,
                    "trgaph" => row.gap = number.clamp(0, 31_680),
                    "trrh" => row.height = number,
                    "trhdr" => row.is_heading = true,
                    "trql" => row.align = Some(Align::Start),
                    "trqc" => row.align = Some(Align::Center),
                    "trqr" => row.align = Some(Align::End),
                    "trpaddt" => row.margins[0] = value,
                    "trpaddr" => row.margins[1] = value,
                    "trpaddb" => row.margins[2] = value,
                    "trpaddl" => row.margins[3] = value,
                    "clmrg" => row.cell.is_joined = true,
                    "clvmgf" => row.cell.merge = Merge::Start,
                    "clvmrg" => row.cell.merge = Merge::Below,
                    "clcbpat" => row.cell.fill = fill,
                    "clvertalt" => row.cell.align = VerticalAlign::Top,
                    "clvertalc" => row.cell.align = VerticalAlign::Center,
                    "clvertalb" => row.cell.align = VerticalAlign::Bottom,
                    "cellx" => {
                        let mut cell = std::mem::take(&mut row.cell);
                        cell.right = number;
                        row.cells.push(cell);
                    }
                    "intbl" => self.state.is_table = true,
                    "itap" => {
                        self.state.is_table = number > 0;
                        self.state.level = usize::try_from(number).unwrap_or(1).max(1);
                    }
                    _ => return false,
                }
                return true;
            }
        };
        self.side = Some(side);
        true
    }
}
