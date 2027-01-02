//! Где лежат итоги сводных таблиц. Книга не знает, как они построены: карту
//! даёт редактор, пользуется ею GETPIVOTDATA.

use crate::address::{Range, SheetId};
use crate::value::Value;

use super::Book;

/// Значение поля, которое относится к строке или столбцу сводной.
#[derive(Debug, Clone, PartialEq)]
pub struct PivotPlaceKey {
    /// Имена поля строчными буквами.
    pub names: Vec<String>,
    pub value: Value,
    /// Подпись, которую задали вместо значения.
    pub caption: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PivotData {
    pub sheet: SheetId,
    /// Готовая область и строки фильтра над ней.
    pub areas: Vec<Range>,
    /// Имена каждого значения строчными буквами: своё и поля источника.
    pub values: Vec<Vec<String>>,
    /// Строки листа, номера значений и группы, итог которых в них стоит. Номер
    /// есть только на той оси, где стоят значения.
    pub rows: Vec<(u32, Option<usize>, Vec<PivotPlaceKey>)>,
    /// То же для столбцов.
    pub columns: Vec<(u32, Option<usize>, Vec<PivotPlaceKey>)>,
    /// Поля фильтра, в которых выбрано одно значение.
    pub pages: Vec<PivotPlaceKey>,
}

impl Book {
    pub fn set_pivots(&mut self, pivots: Vec<PivotData>) {
        self.pivots = pivots;
    }

    pub fn pivots(&self) -> &[PivotData] {
        &self.pivots
    }
}
