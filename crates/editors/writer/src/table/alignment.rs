//! Выравнивание относится к ячейке по вертикали и ко всем её абзацам по горизонтали.
use super::{CellAlign, CellArea, CellsContent, outside};
use crate::{Alignment, Document, EditError, Operation, Place, Selection, WriterTransaction};
use ro_i18n::Phrase;

impl Document {
    pub fn align_cells(
        &self,
        selection: &Selection,
        horizontal: Alignment,
        vertical: CellAlign,
        whole: bool,
    ) -> Result<WriterTransaction, EditError> {
        let (index, first, last) = self.selected_cells(selection).ok_or_else(outside)?;
        let original = self.regular_table(index)?;
        let area = if whole {
            CellArea {
                row: 0,
                column: 0,
                rows: original.rows,
                columns: original.columns,
            }
        } else if first == last {
            original.area_at(first.0, first.1)
        } else {
            self.merged_area(index, first, last)?
        };
        let mut table = original.clone();
        let mut ops = Vec::new();
        let range = self.table_range(index);
        let paragraphs = &self.paragraphs()[range.clone()];
        for (i, p) in paragraphs.iter().enumerate() {
            let Place::Cell { row, column, .. } = p.place else {
                continue;
            };
            if !area.contains(row, column) {
                continue;
            }
            if table.cell_align(row, column) != vertical {
                table
                    .edges
                    .vertical
                    .entry(row)
                    .or_default()
                    .insert(column, vertical);
            }
            // Интервал после единственного абзаца смещает видимый текст вверх.
            // Делим только унаследованный интервал, сохраняя общую высоту.
            if vertical == CellAlign::Center
                && p.format.space_before.is_none()
                && p.format.space_after.is_none()
                && p.format.auto_before.is_none()
                && p.format.auto_after.is_none()
                && (i == 0 || paragraphs[i - 1].place != p.place)
                && paragraphs
                    .get(i + 1)
                    .is_none_or(|next| next.place != p.place)
            {
                let inherited = self.paragraph_format(p);
                let before = inherited.space_before.unwrap_or(0);
                let after = inherited.space_after.unwrap_or(0);
                if inherited.auto_before != Some(true)
                    && inherited.auto_after != Some(true)
                    && before != after
                    && before >= 0
                    && after >= 0
                    && let Some(total) = before.checked_add(after)
                {
                    let mut format = p.format.clone();
                    format.alignment = Some(horizontal);
                    format.space_before = Some(total / 2);
                    format.space_after = Some(total - total / 2);
                    ops.push(Operation::ParagraphLayout(p.id, Box::new(format)));
                    continue;
                }
            }
            if p.format.alignment != Some(horizontal) {
                ops.push(Operation::SetAlignment {
                    paragraph: p.id,
                    alignment: Some(horizontal),
                });
            }
        }
        if table.edges.vertical != original.edges.vertical {
            // Меняем только свойства таблицы, абзацы остаются на своих местах.
            ops.push(Operation::Cells(Box::new(CellsContent {
                index,
                at: range.start,
                count: 0,
                table,
                paragraphs: vec![],
            })));
        }
        Ok(WriterTransaction::new(
            Phrase::new("Выравнивание ячеек", "Align cells"),
            ops,
        ))
    }
}
