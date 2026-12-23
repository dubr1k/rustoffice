//! Таблицы Excel: диапазон с именем, заголовками, итогами и стилем. Имя,
//! место и столбцы знает движок формул, вид таблицы — оформление листа.

mod commands;
mod headers;
mod style;
mod total;

pub use commands::TableEdit;
pub use style::{Place, TableStyle, ThemeColors};
pub(crate) use style::{line, mix};
pub use total::{ColumnTotal, TotalKind};

use ro_calc::{CellKey, SheetId, Table, TableUndo};

use crate::{EditError, Operation, Workbook};

/// Вид таблицы и её место в файле.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TableLook {
    /// Имя таблицы, к которой относится вид.
    pub name: String,
    /// Имя стиля, например `TableStyleMedium2`. `None` — без оформления.
    pub style: Option<String>,
    pub first_column: bool,
    pub last_column: bool,
    pub banded_rows: bool,
    pub banded_columns: bool,
    /// Есть ли кнопки отбора в заголовке.
    pub has_filter: bool,
    /// Строки приходят из запроса или схемы XML: размер и столбцы не меняются.
    pub is_linked: bool,
    /// Номер таблицы на листе исходного файла.
    pub origin: Option<usize>,
}

impl TableLook {
    /// Стиль, который Excel предлагает новой таблице.
    pub const STYLE: &str = "TableStyleMedium2";

    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            style: Some(Self::STYLE.to_owned()),
            first_column: false,
            last_column: false,
            banded_rows: true,
            banded_columns: false,
            has_filter: true,
            is_linked: false,
            origin: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SheetTable {
    pub table: Table,
    pub look: TableLook,
}

/// Что вернёт отмена правки таблицы.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct OldTable {
    book: TableUndo,
    /// Прежний вид и его место среди таблиц листа.
    look: Option<(SheetId, usize, TableLook)>,
}

impl Workbook {
    /// Таблицы листа.
    pub fn tables(&self, sheet: SheetId) -> Vec<SheetTable> {
        let tables = self.book.tables().iter();
        let own = tables.filter(|table| table.sheet == sheet);
        own.map(|table| self.with_look(table)).collect()
    }

    pub fn table(&self, name: &str) -> Option<SheetTable> {
        self.book.table(name).map(|table| self.with_look(table))
    }

    pub fn table_at(&self, key: CellKey) -> Option<SheetTable> {
        self.book.table_at(key).map(|table| self.with_look(table))
    }

    fn with_look(&self, table: &Table) -> SheetTable {
        let layout = self.layout(table.sheet);
        let mut looks = layout.into_iter().flat_map(|layout| &layout.tables);
        let look = looks.find(|look| look.name == table.name).cloned();
        SheetTable {
            table: table.clone(),
            look: look.unwrap_or_else(|| TableLook {
                style: None,
                ..TableLook::new(&table.name)
            }),
        }
    }

    /// Ставит таблицу вместо прежней с именем `name`. Без `table` прежняя
    /// становится обычным диапазоном, без `name` добавляется новая.
    pub(crate) fn apply_table(
        &mut self,
        name: Option<&str>,
        table: Option<&SheetTable>,
        undo: Option<&OldTable>,
    ) -> Result<Operation, EditError> {
        if let Some(undo) = undo {
            return self.undo_table(undo);
        }
        let known = name.and_then(|name| self.table(name));
        for sheet in [&known.as_ref(), &table].into_iter().flatten() {
            self.check_rules_lock(sheet.table.sheet)?;
        }
        let own = table.map(|table| table.table.clone());
        let book = self.book.change_table(name, own)?;
        let mut old = OldTable { book, look: None };
        let mut place = None;
        if let Some(known) = known {
            let looks = &mut self.sheet_layout(known.table.sheet)?.tables;
            let index = looks.iter().position(|look| look.name == known.look.name);
            if let Some(index) = index {
                let look = looks.remove(index);
                old.look = Some((known.table.sheet, index, look));
                place = Some(index);
            }
        }
        if let Some(SheetTable { table, look }) = table {
            let looks = &mut self.sheet_layout(table.sheet)?.tables;
            let look = TableLook {
                name: table.name.clone(),
                ..look.clone()
            };
            looks.insert(place.unwrap_or(looks.len()).min(looks.len()), look);
        }
        Ok(Operation::SetTable {
            name: table.map(|table| table.table.name.clone()),
            table: None,
            undo: Some(Box::new(old)),
        })
    }

    fn undo_table(&mut self, undo: &OldTable) -> Result<Operation, EditError> {
        let current = self.book.restore_table(&undo.book)?;
        let mut again = None;
        if let Some(table) = current {
            let looks = &mut self.sheet_layout(table.sheet)?.tables;
            let index = looks.iter().position(|look| look.name == table.name);
            let look = index.map(|index| looks.remove(index));
            let look = look.unwrap_or_else(|| TableLook::new(&table.name));
            again = Some(Box::new(SheetTable { table, look }));
        }
        if let Some((sheet, index, look)) = &undo.look {
            let looks = &mut self.sheet_layout(*sheet)?.tables;
            looks.insert((*index).min(looks.len()), look.clone());
        }
        Ok(Operation::SetTable {
            name: undo.book.previous().map(|table| table.name.clone()),
            table: again,
            undo: None,
        })
    }
}
