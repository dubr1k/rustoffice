//! Таблица внутри ячейки другой таблицы.

use crate::{Document, Place, Table};

impl Document {
    /// Самая внешняя таблица, в которой лежит данная.
    pub fn outer_table(&self, number: u32) -> u32 {
        let mut outer = number;
        while let Some(Place::Cell { table, .. }) =
            self.tables.get(outer as usize).map(|table| table.place)
        {
            // Внешняя таблица всегда начинается раньше вложенной.
            if table >= outer {
                break;
            }
            outer = table;
        }
        outer
    }

    /// Ширина текста внутри ячейки в двадцатых долях пункта.
    pub(super) fn cell_width(&self, place: Place) -> Option<u32> {
        let Place::Cell { table, row, column } = place else {
            return None;
        };
        let table = self.tables.get(table as usize)?;
        let area = table.area_at(row, column);
        let first = area.column as usize;
        let widths = table.widths.get(first..first + area.columns as usize)?;
        let margins = table.cell_margins(area.row, area.column).0;
        let margins = (margins[0] + margins[2]).max(0) as u32;
        Some(widths.iter().sum::<u32>().saturating_sub(margins))
    }

    /// Сколько таблиц стоит прямо в ячейках этой.
    pub(super) fn count_nested(&mut self, place: Place, change: impl Fn(u32) -> u32) {
        if let Place::Cell { table, .. } = place
            && let Some(table) = self.tables.get_mut(table as usize)
        {
            table.nested = change(table.nested);
        }
    }
}

impl Table {
    /// Таблицу можно удалить, ничего не потеряв.
    pub fn is_removable(&self) -> bool {
        !self.protected_removal && self.nested == 0
    }
}
