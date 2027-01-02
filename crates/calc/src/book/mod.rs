//! Книга: ячейки, имена, таблицы и пересчёт.

mod cells;
mod cube;
mod display;
mod error;
mod fields;
mod graph;
mod links;
mod names;
mod parallel;
mod pivots;
pub(crate) mod places;
mod recalc;
mod reorder;
mod sheets;
mod structure;
mod tables;
mod web;
mod wire;

pub use cells::{
    CalculationState, CellView, Formula, FormulaKind, SheetData, StoredCell, ValueSource,
};
pub(crate) use cells::{Content, Record};
pub use error::BookError;
pub use links::{BookLink, LinkKind, LinkedName, LinkedRanges, LinkedSheet, link_specs, map_books};
pub use names::{DefinedName, Table, TableColumn};
pub use pivots::{PivotData, PivotPlaceKey, PivotSpot};
pub use recalc::Recalculation;
pub use reorder::Reordered;
pub use sheets::DetachedSheet;
pub use structure::Displaced;
pub use tables::{TableChange, TableUndo, follow_tables};

use std::collections::{BTreeSet, HashMap};

use graph::Graph;

use crate::address::{Cell, CellKey, Range, SheetId};
use crate::eval::Environment;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CalculationMode {
    #[default]
    Automatic,
    Manual,
}

/// Параметры расчёта книги.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    pub mode: CalculationMode,
    /// Разрешены ли циклические ссылки с повторением.
    pub iterate: bool,
    pub max_iterations: u32,
    pub max_change: f64,
    pub date_1904: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            mode: CalculationMode::Automatic,
            iterate: false,
            max_iterations: 100,
            max_change: 0.001,
            date_1904: false,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Book {
    pub environment: Environment,
    pub settings: Settings,
    sheets: Vec<SheetData>,
    next_sheet: u32,
    /// Откуда берутся номера новых листов. Пустой промежуток — любые.
    sheet_range: std::ops::Range<u32>,
    names: Vec<DefinedName>,
    tables: Vec<Table>,
    links: Vec<std::sync::Arc<BookLink>>,
    pivots: Vec<PivotData>,
    web: HashMap<String, std::sync::Arc<str>>,
    cube: Option<std::sync::Arc<dyn crate::cube::Cube>>,
    graph: Graph,
    /// Изменённые ячейки, последствия которых ещё не посчитаны.
    changed: BTreeSet<CellKey>,
    /// Занятые результатом области по ячейке с формулой.
    spills: HashMap<CellKey, Range>,
    /// Области, куда результат не поместился.
    blocked: HashMap<CellKey, Range>,
    /// Идёт пересчёт: столбцам можно строить указатели значений.
    is_running: bool,
}

impl Book {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn sheets(&self) -> &[SheetData] {
        &self.sheets
    }

    pub fn sheet(&self, id: SheetId) -> Option<&SheetData> {
        let own = self.sheets.iter().find(|sheet| sheet.id == id);
        own.or_else(|| self.linked_sheet(id))
    }

    pub(crate) fn sheet_mut(&mut self, id: SheetId) -> Option<&mut SheetData> {
        self.sheets.iter_mut().find(|sheet| sheet.id == id)
    }

    pub fn sheet_by_name(&self, name: &str) -> Option<&SheetData> {
        let wanted = name.to_lowercase();
        self.sheets
            .iter()
            .find(|sheet| sheet.name.to_lowercase() == wanted)
    }

    pub fn add_sheet(&mut self, name: &str) -> Result<SheetId, BookError> {
        check_sheet_name(name)?;
        if self.sheet_by_name(name).is_some() {
            return Err(BookError::DuplicateSheet(name.into()));
        }
        let id = SheetId(self.next_sheet);
        self.meet_sheet(id);
        self.sheets.push(SheetData::new(id, name));
        Ok(id)
    }

    /// Скрытые вручную и фильтром строки. От них зависят SUBTOTAL и AGGREGATE.
    pub fn set_hidden_rows(
        &mut self,
        sheet: SheetId,
        hidden: impl IntoIterator<Item = u32>,
        filtered: impl IntoIterator<Item = u32>,
    ) {
        if let Some(sheet) = self.sheet_mut(sheet) {
            sheet.hidden_rows = hidden.into_iter().collect();
            sheet.filtered_rows = filtered.into_iter().collect();
        }
    }

    /// Замена при правке, в отличие от загрузки, требует пересчёта итогов.
    /// Зависимости от видимости учитываются для всех занятых столбцов листа.
    pub fn replace_filtered_rows(&mut self, sheet: SheetId, rows: BTreeSet<u32>) -> BTreeSet<u32> {
        self.replace_rows(sheet, rows, |data| &mut data.filtered_rows)
    }

    /// То же для строк, скрытых вручную: от них зависят SUBTOTAL с кодами
    /// 101–111 и AGGREGATE.
    pub fn replace_hidden_rows(&mut self, sheet: SheetId, rows: BTreeSet<u32>) -> BTreeSet<u32> {
        self.replace_rows(sheet, rows, |data| &mut data.hidden_rows)
    }

    fn replace_rows(
        &mut self,
        sheet: SheetId,
        rows: BTreeSet<u32>,
        set: impl Fn(&mut SheetData) -> &mut BTreeSet<u32>,
    ) -> BTreeSet<u32> {
        let Some(data) = self.sheets.iter_mut().find(|data| data.id == sheet) else {
            return BTreeSet::new();
        };
        let mut changed: BTreeSet<u32> = set(data).symmetric_difference(&rows).copied().collect();
        let had_filter = !data.filtered_rows.is_empty();
        let old = std::mem::replace(set(data), rows);
        // С первым фильтром из итогов уходят и строки, скрытые вручную, с
        // последним — возвращаются.
        if had_filter == data.filtered_rows.is_empty() {
            changed.extend(&data.hidden_rows);
        }
        if !changed.is_empty() {
            self.changed.extend(
                data.values()
                    .filter(|(cell, _)| changed.contains(&cell.row))
                    .map(|(cell, _)| CellKey::new(sheet, cell)),
            );
        }
        old
    }

    /// Последние занятые строка и столбец среди всех листов.
    pub(crate) fn used_extent(&self) -> Cell {
        let mut extent = Cell::default();
        let linked = self.links.iter().flat_map(|link| &link.sheets);
        for sheet in self.sheets.iter().chain(linked.map(LinkedSheet::data)) {
            let used = sheet.extent();
            extent.row = extent.row.max(used.row);
            extent.column = extent.column.max(used.column);
        }
        extent
    }
}

pub(crate) fn check_sheet_name(name: &str) -> Result<(), BookError> {
    let valid = !name.is_empty()
        && name.chars().count() <= 31
        && !name.contains([':', '\\', '/', '?', '*', '[', ']'])
        && !name.starts_with('\'')
        && !name.ends_with('\'');
    if valid {
        Ok(())
    } else {
        Err(BookError::InvalidSheetName(name.into()))
    }
}
