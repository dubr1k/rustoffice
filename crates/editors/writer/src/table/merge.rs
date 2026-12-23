//! Объединение и разделение ячеек.

use std::collections::HashSet;

use ro_i18n::Phrase;

use super::cells::{CellArea, CellPlace, cell_of};
use super::{outside, protected};
use crate::{
    Document, EditError, Paragraph, ParagraphId, Place, Position, Selection, WriterTransaction,
};

impl Document {
    /// Ячейка, которая получится из блока между двумя ячейками.
    pub fn merged_area(
        &self,
        number: usize,
        from: CellPlace,
        to: CellPlace,
    ) -> Result<CellArea, EditError> {
        let table = self.regular_table(number)?;
        if [from, to]
            .iter()
            .any(|(row, column)| *row >= table.rows || *column >= table.columns)
        {
            return Err(outside());
        }
        let (first, last) = (table.area_at(from.0, from.1), table.area_at(to.0, to.1));
        if first == last {
            return Err(EditError::Structure(Phrase::new(
                "Для объединения выделите хотя бы две ячейки",
                "Select at least two cells to merge",
            )));
        }
        let whole = first.join(&last);
        if table.merged_areas().any(|area| whole.cuts(&area)) {
            return Err(EditError::Structure(Phrase::new(
                "Граница блока проходит через объединённую ячейку. Захватите её целиком",
                "The block cuts through a merged cell. Include the whole cell",
            )));
        }
        Ok(whole)
    }

    pub fn can_merge_cells(&self, selection: &Selection) -> bool {
        self.selected_cells(selection)
            .is_some_and(|(table, from, to)| self.merged_area(table, from, to).is_ok())
    }

    pub fn can_split_cell(&self, selection: &Selection) -> bool {
        self.selected_cells(selection)
            .is_some_and(|(number, from, to)| {
                from == to
                    && self
                        .regular_table(number)
                        .is_ok_and(|table| table.area_at(from.0, from.1).is_merged())
            })
    }

    /// Объединяет прямоугольник ячеек. Абзацы собираются в первой в порядке
    /// чтения, пустые отбрасываются.
    pub fn merge_cells(
        &self,
        number: usize,
        from: CellPlace,
        to: CellPlace,
    ) -> Result<WriterTransaction, EditError> {
        let whole = self.merged_area(number, from, to)?;
        let mut table = self.tables[number].clone();
        // Конец закладки или примечания может стоять и в пустом абзаце.
        let linked: HashSet<ParagraphId> = table
            .ranges
            .iter()
            .flat_map(|(first, last)| [*first, *last])
            .collect();
        let own = &self.paragraphs()[self.table_range(number)];
        let is_inside = |paragraph: &Paragraph| {
            cell_of(paragraph).is_some_and(|(_, row, column)| whole.contains(row, column))
        };
        let is_kept = |p: &Paragraph| !p.is_empty() || linked.contains(&p.id);
        let first = own.iter().find(|p| is_inside(p)).ok_or_else(protected)?.id;
        let has_content = own.iter().any(|p| is_inside(p) && is_kept(p));
        let mut paragraphs = Vec::with_capacity(own.len());
        let mut caret = None;
        for paragraph in own {
            if !is_inside(paragraph) {
                paragraphs.push(paragraph.clone());
            } else if is_kept(paragraph) || (!has_content && paragraph.id == first) {
                caret.get_or_insert(paragraph.id);
                paragraphs.push(Paragraph {
                    place: Place::Cell {
                        table: number as u32,
                        row: whole.row,
                        column: whole.column,
                    },
                    ..paragraph.clone()
                });
            }
        }
        table
            .spans
            .retain(|(row, column), _| !whole.contains(*row, *column));
        table.set_area(whole);
        let operation = self.arranged(number, table, paragraphs)?;
        let label = Phrase::new("Объединение ячеек", "Merge cells");
        Ok(WriterTransaction::single(label, operation)
            .select(Selection::caret(Position::new(caret.unwrap_or(first), 0))))
    }

    /// Возвращает объединённой ячейке прежние границы. Содержимое остаётся в
    /// первой, остальные получают по пустому абзацу.
    pub fn split_cell(
        &self,
        number: usize,
        (row, column): CellPlace,
    ) -> Result<WriterTransaction, EditError> {
        let known = self.regular_table(number)?;
        if row >= known.rows || column >= known.columns {
            return Err(outside());
        }
        let area = known.area_at(row, column);
        if !area.is_merged() {
            return Err(EditError::Structure(Phrase::new(
                "Разделить можно только объединённую ячейку",
                "Only a merged cell can be split",
            )));
        }
        let mut table = known.clone();
        table.spans.remove(&(area.row, area.column));
        let mut paragraphs = self.paragraphs()[self.table_range(number)].to_vec();
        let mut pattern = self.cell(number as u32, area.row, area.column);
        let pattern = pattern.next().ok_or_else(protected)?.clone();
        for row in area.row..area.row + area.rows {
            for column in area.column..area.column + area.columns {
                if (row, column) != (area.row, area.column) {
                    let added = paragraphs.len();
                    paragraphs.push(self.blank_cell(&pattern, added, (number, row, column)));
                }
            }
        }
        let operation = self.arranged(number, table, paragraphs)?;
        let label = Phrase::new("Разделение ячейки", "Split cell");
        Ok(WriterTransaction::single(label, operation)
            .select(Selection::caret(Position::new(pattern.id, 0))))
    }
}
