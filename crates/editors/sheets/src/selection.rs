use ro_calc::{Cell, CellKey, Range, SheetId};

/// Выделенный диапазон. `active` — ячейка, в которую попадёт ввод.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct Selection {
    pub sheet: SheetId,
    pub active: Cell,
    /// Угол, противоположный активной ячейке.
    pub anchor: Cell,
}

impl Selection {
    pub fn cell(key: CellKey) -> Self {
        Self {
            sheet: key.sheet,
            active: key.cell,
            anchor: key.cell,
        }
    }

    pub fn range(&self) -> Range {
        Range::new(self.active, self.anchor)
    }

    pub fn key(&self) -> CellKey {
        CellKey::new(self.sheet, self.active)
    }
}
