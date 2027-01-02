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

/// Строка или столбец листа с итогом сводной.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PivotSpot {
    /// Номер строки или столбца листа.
    pub place: u32,
    /// Номер значения. Есть только на той оси, где стоят значения.
    pub value: Option<usize>,
    /// Имена своей функции итога строчными буквами. У обычного итога их нет.
    pub total: Vec<String>,
    pub keys: Vec<PivotPlaceKey>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PivotData {
    pub sheet: SheetId,
    /// Готовая область и строки фильтра над ней.
    pub areas: Vec<Range>,
    /// Имена каждого значения строчными буквами: своё и поля источника.
    pub values: Vec<Vec<String>>,
    pub rows: Vec<PivotSpot>,
    pub columns: Vec<PivotSpot>,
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
