//! Карта готовых сводных для функции ПОЛУЧИТЬ.ДАННЫЕ.СВОДНОЙ.ТАБЛИЦЫ.

use ro_calc::{PivotData, PivotPlaceKey, SheetId};

use super::{PivotLine, PivotTable};
use crate::Workbook;

impl PivotTable {
    fn data(&self, sheet: SheetId) -> PivotData {
        let keys = |axis: &[usize], line: &PivotLine| -> Vec<PivotPlaceKey> {
            axis.iter()
                .zip(&line.path)
                .filter_map(|(field, item)| {
                    let field = self.fields.get(*field)?;
                    let item = field.items.get(*item)?;
                    Some(PivotPlaceKey {
                        names: vec![field.name.to_lowercase(), field.title().to_lowercase()],
                        value: item.value.clone(),
                        caption: item.caption.clone(),
                    })
                })
                .collect()
        };
        let start = self.range.start;
        let rows = (start.row + self.header_rows..).zip(&self.row_lines);
        let columns = (start.column + self.label_columns..).zip(&self.column_lines);
        let pages = self.pages.iter().filter_map(|field| {
            let field = self.fields.get(*field)?;
            let mut shown = field.items.iter().filter(|item| !item.is_hidden);
            let item = shown.next().filter(|_| shown.next().is_none())?;
            Some(PivotPlaceKey {
                names: vec![field.name.to_lowercase(), field.title().to_lowercase()],
                value: item.value.clone(),
                caption: item.caption.clone(),
            })
        });
        PivotData {
            sheet,
            areas: self.areas().collect(),
            values: self
                .values
                .iter()
                .map(|value| {
                    let field = self.fields.get(value.field);
                    let field = field.map_or("", |field| &field.name);
                    vec![value.name.to_lowercase(), field.to_lowercase()]
                })
                .collect(),
            rows: rows
                .map(|(row, line)| (row, keys(&self.rows, line)))
                .collect(),
            columns: columns
                .map(|(column, line)| (column, line.value, keys(&self.columns, line)))
                .collect(),
            pages: pages.collect(),
        }
    }
}

impl Workbook {
    /// Сообщает движку формул, где лежат итоги сводных.
    pub fn publish_pivots(&mut self) {
        let data = self.pivots().map(|(sheet, pivot)| pivot.data(sheet));
        let data = data.collect();
        self.book.set_pivots(data);
    }
}
