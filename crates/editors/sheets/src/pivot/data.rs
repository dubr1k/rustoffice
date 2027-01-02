//! Карта готовых сводных для функции ПОЛУЧИТЬ.ДАННЫЕ.СВОДНОЙ.ТАБЛИЦЫ.

use ro_calc::{PivotData, PivotPlaceKey, SheetId, Value};
use ro_i18n::Language;

use super::subtotal::Measure;
use super::{PivotField, PivotItem, PivotLine, PivotTable};
use crate::Workbook;

/// Подпись значения. Группу дат называют и подписью, и номером.
fn caption(field: &PivotField, item: &PivotItem, language: Language) -> Option<String> {
    item.caption
        .clone()
        .or_else(|| match (&field.group, &item.value) {
            (Some(group), Value::Number(number)) => Some(group.part.label(*number, language)),
            _ => None,
        })
}

impl PivotTable {
    fn data(&self, sheet: SheetId, language: Language) -> PivotData {
        let keys = |axis: &[usize], line: &PivotLine| -> Vec<PivotPlaceKey> {
            axis.iter()
                .zip(&line.path)
                .filter_map(|(field, item)| {
                    let field = self.fields.get(*field)?;
                    let item = field.items.get(*item)?;
                    Some(PivotPlaceKey {
                        names: vec![field.name.to_lowercase(), field.title().to_lowercase()],
                        value: item.value.clone(),
                        caption: caption(field, item, language),
                    })
                })
                .collect()
        };
        let start = self.range.start;
        // Функция берёт только обычные итоги. Группы, у которых их нет, она не
        // находит.
        let is_usual = |axis: &[usize], line: &PivotLine| {
            line.total.is_none() && self.measure(axis, line) != Measure::Nothing
        };
        let rows = (start.row + self.header_rows..).zip(&self.row_lines);
        let rows = rows.filter(|(_, line)| is_usual(&self.rows, line));
        let columns = (start.column + self.label_columns..).zip(&self.column_lines);
        let columns = columns.filter(|(_, line)| is_usual(&self.columns, line));
        let pages = self.pages.iter().filter_map(|field| {
            let field = self.fields.get(*field)?;
            let mut shown = field.items.iter().filter(|item| !item.is_hidden);
            let item = shown.next().filter(|_| shown.next().is_none())?;
            Some(PivotPlaceKey {
                names: vec![field.name.to_lowercase(), field.title().to_lowercase()],
                value: item.value.clone(),
                caption: caption(field, item, language),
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
                .map(|(row, line)| {
                    let value = self.splits_rows().then_some(line.value);
                    (row, value, keys(&self.rows, line))
                })
                .collect(),
            columns: columns
                .map(|(column, line)| {
                    let value = (!self.splits_rows()).then_some(line.value);
                    (column, value, keys(&self.columns, line))
                })
                .collect(),
            pages: pages.collect(),
        }
    }
}

impl Workbook {
    /// Сообщает движку формул, где лежат итоги сводных.
    pub fn publish_pivots(&mut self) {
        let language = self.book.environment.language;
        let data = self
            .pivots()
            .map(|(sheet, pivot)| pivot.data(sheet, language));
        let data = data.collect();
        self.book.set_pivots(data);
    }
}
