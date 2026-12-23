//! Вставка и удаление строк и столбцов, переименование листов.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use super::cells::deep;
use super::{
    Book, BookError, Content, DefinedName, Formula, FormulaKind, Record, StoredCell, Table,
    ValueSource, check_sheet_name,
};
use crate::address::{Cell, CellKey, MAX_COLUMNS, MAX_ROWS, Range, SheetId};
use crate::syntax::{
    Expr, StructureEdit, offset_references, rename_sheet, restructure, restructure_name,
};

/// Что обратная правка структуры сама не вернёт: удалённые ячейки и формулы,
/// ссылки которых потеряли часть диапазона.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Displaced {
    cells: Vec<(CellKey, StoredCell)>,
    names: Vec<DefinedName>,
    tables: Vec<(String, Range)>,
    hidden_rows: BTreeSet<u32>,
    filtered_rows: BTreeSet<u32>,
}

impl Displaced {
    /// Вернёт ли обратная правка содержимое этой ячейки.
    pub fn holds(&self, key: CellKey) -> bool {
        self.cells.iter().any(|(known, _)| *known == key)
    }
}

/// Где записано выражение.
#[derive(Clone, Copy)]
pub(super) enum Home<'a> {
    /// Ячейка листа с этим именем.
    Cell(&'a str),
    /// Имя, ограниченное листом. Пустая строка означает всю книгу.
    Name(&'a str),
}

pub(super) type Change<'a> = &'a (dyn Fn(Expr, Home<'_>) -> Expr + Sync);

impl Book {
    /// Меняет имя листа и все ссылки на него.
    pub fn rename_sheet(&mut self, id: SheetId, name: &str) -> Result<Displaced, BookError> {
        check_sheet_name(name)?;
        if self.sheet_by_name(name).is_some_and(|sheet| sheet.id != id) {
            return Err(BookError::DuplicateSheet(name.into()));
        }
        let sheet = self.sheet(id).ok_or(BookError::UnknownSheet)?;
        let previous = sheet.name.clone();
        self.check_formulas()?;
        let displaced = self.rewrite(
            &|expr, _| rename_sheet(expr, &previous, name),
            &|expr, _| rename_sheet(expr, name, &previous),
        );
        if let Some(sheet) = self.sheet_mut(id) {
            sheet.name = name.to_owned();
        }
        self.rebuild();
        Ok(displaced)
    }

    /// Вставляет или удаляет строки и столбцы. Ссылки, имена и таблицы следуют
    /// за данными, ссылки на удалённое становятся #REF!.
    pub fn restructure(
        &mut self,
        id: SheetId,
        edit: StructureEdit,
    ) -> Result<Displaced, BookError> {
        let sheet = self.sheet(id).ok_or(BookError::UnknownSheet)?;
        let name = sheet.name.clone();
        let extent = sheet.extent();
        let (at, count) = edit.span();
        let (last, limit) = match edit.is_rows() {
            true => (extent.row, MAX_ROWS),
            false => (extent.column, MAX_COLUMNS),
        };
        // Данные у края листа некуда сдвинуть.
        let overflows = edit.is_insertion() && last >= at && last.saturating_add(count) >= limit;
        if overflows || !edit.fits() {
            return Err(BookError::OutOfSheet);
        }
        self.check_arrays(id, edit)?;
        self.check_tables(id, edit)?;
        self.check_formulas()?;
        let back = edit.inverse();
        let removed = self.removed(id, edit);
        let mut displaced = self.rewrite(
            &|expr, home| apply(expr, &name, home, edit),
            &|expr, home| apply(expr, &name, home, back),
        );
        // Удалённая ячейка важнее переписанной формулы в ней.
        displaced
            .cells
            .retain(|(key, _)| key.sheet != id || edit.cell(key.cell).is_some());
        displaced.cells.extend(removed);
        self.move_cells(id, edit);
        self.move_rows(id, edit, &mut displaced);
        for table in self.tables.iter_mut().filter(|table| table.sheet == id) {
            let Some(range) = edit.range(table.range) else {
                continue;
            };
            if back.range(range) != Some(table.range) {
                displaced.tables.push((table.name.clone(), table.range));
            }
            table.range = range;
        }
        self.changed.clear();
        self.rebuild();
        Ok(displaced)
    }

    /// Дополняет обратную правку тем, что сохранила прямая.
    pub fn restore(&mut self, displaced: &Displaced, sheet: SheetId) -> Result<(), BookError> {
        for (name, range) in &displaced.tables {
            if let Some(table) = self.tables.iter_mut().find(|table| table.name == *name) {
                table.range = *range;
            }
        }
        for name in &displaced.names {
            let same = |known: &&mut DefinedName| {
                known.scope == name.scope && super::names::same_name(&known.name, &name.name)
            };
            if let Some(known) = self.names.iter_mut().find(same) {
                known.clone_from(name);
            }
        }
        if let Some(sheet) = self.sheet_mut(sheet) {
            sheet.hidden_rows.extend(&displaced.hidden_rows);
            sheet.filtered_rows.extend(&displaced.filtered_rows);
        }
        if !displaced.tables.is_empty() || !displaced.names.is_empty() {
            self.rebuild();
        }
        for (key, stored) in &displaced.cells {
            self.restore_cell(*key, stored.clone())?;
        }
        Ok(())
    }

    /// Ячейки, которые исчезнут вместе со строками или столбцами.
    fn removed(&self, id: SheetId, edit: StructureEdit) -> Vec<(CellKey, StoredCell)> {
        let Some(sheet) = self.sheet(id).filter(|_| !edit.is_insertion()) else {
            return Vec::new();
        };
        let (at, count) = edit.span();
        let last = at + count - 1;
        let range = if edit.is_rows() {
            Range::new(Cell::new(at, 0), Cell::new(last, MAX_COLUMNS - 1))
        } else {
            Range::new(Cell::new(0, at), Cell::new(MAX_ROWS - 1, last))
        };
        sheet
            .records_in(range)
            .filter(|(_, record)| !matches!(record.content, Content::Spilled(_)))
            .map(|(cell, _)| CellKey::new(id, cell))
            .map(|key| (key, self.store_cell(key)))
            .collect()
    }

    /// Переносит записи вместе с разлитыми значениями. Разлив, который правка
    /// разрезала, формула построит заново.
    fn move_cells(&mut self, id: SheetId, edit: StructureEdit) {
        let mut owners: HashMap<Cell, Cell> = HashMap::new();
        let mut spills = HashMap::new();
        let mut cut = Vec::new();
        for (key, range) in std::mem::take(&mut self.spills) {
            if key.sheet != id {
                spills.insert(key, range);
                continue;
            }
            let owner = edit.cell(key.cell);
            let moved = edit
                .range(range)
                .filter(|moved| moved.rows() == range.rows() && moved.columns() == range.columns());
            match (owner, moved) {
                (Some(owner), Some(moved)) => {
                    owners.insert(key.cell, owner);
                    spills.insert(CellKey::new(id, owner), moved);
                }
                (Some(owner), None) => cut.push(owner),
                (None, _) => {}
            }
        }
        self.spills = spills;
        self.blocked = std::mem::take(&mut self.blocked)
            .into_iter()
            .filter_map(|(key, range)| {
                if key.sheet != id {
                    return Some((key, range));
                }
                Some((CellKey::new(id, edit.cell(key.cell)?), edit.range(range)?))
            })
            .collect();
        let Some(sheet) = self.sheet_mut(id) else {
            return;
        };
        let mut moved: BTreeMap<u32, BTreeMap<u32, Record>> = BTreeMap::new();
        for (column, rows) in std::mem::take(&mut sheet.columns) {
            for (row, mut record) in rows {
                let Some(cell) = edit.cell(Cell::new(row, column)) else {
                    continue;
                };
                if let Content::Spilled(owner) = &mut record.content {
                    let Some(known) = owners.get(owner) else {
                        continue;
                    };
                    *owner = *known;
                }
                moved
                    .entry(cell.column)
                    .or_default()
                    .insert(cell.row, record);
            }
        }
        sheet.columns = moved;
        for owner in cut {
            // Без значения формула вычислится даже в ручном режиме.
            if let Some(record) = sheet.record_mut(owner) {
                record.source = ValueSource::None;
            }
        }
    }

    fn move_rows(&mut self, id: SheetId, edit: StructureEdit, displaced: &mut Displaced) {
        let Some(sheet) = self.sheet_mut(id).filter(|_| edit.is_rows()) else {
            return;
        };
        let shift = |rows: &mut BTreeSet<u32>, lost: &mut BTreeSet<u32>| {
            for row in std::mem::take(rows) {
                match edit.index(row) {
                    Some(moved) => rows.insert(moved),
                    None => lost.insert(row),
                };
            }
        };
        shift(&mut sheet.hidden_rows, &mut displaced.hidden_rows);
        shift(&mut sheet.filtered_rows, &mut displaced.filtered_rows);
    }

    /// Нельзя разрезать старую формулу массива.
    fn check_arrays(&self, id: SheetId, edit: StructureEdit) -> Result<(), BookError> {
        for (key, range) in self.spills.iter().filter(|(key, _)| key.sheet == id) {
            let is_fixed = self
                .formula(*key)
                .is_some_and(|formula| matches!(formula.kind, FormulaKind::Array { .. }));
            let is_cut = edit.range(*range).is_some_and(|moved| {
                moved.rows() != range.rows() || moved.columns() != range.columns()
            });
            if is_fixed && is_cut {
                return Err(BookError::ArrayMember(*key));
            }
        }
        Ok(())
    }

    /// Таблица растёт и сжимается только строками данных. Её заголовок, итоги
    /// и столбцы описаны в файле отдельно.
    fn check_tables(&self, id: SheetId, edit: StructureEdit) -> Result<(), BookError> {
        let (at, count) = edit.span();
        let end = at + count;
        for table in self.tables.iter().filter(|table| table.sheet == id) {
            let Table { range, .. } = table;
            let is_safe = match edit {
                StructureEdit::InsertRows { .. } => true,
                StructureEdit::InsertColumns { .. } => {
                    at <= range.start.column || at > range.end.column
                }
                StructureEdit::DeleteColumns { .. } => {
                    end <= range.start.column || at > range.end.column
                }
                StructureEdit::DeleteRows { .. } => {
                    let first = range.start.row + u32::from(table.has_header);
                    let last = range.end.row - u32::from(table.has_totals);
                    let is_outside = end <= range.start.row || at > range.end.row;
                    let is_data = at >= first && end <= last + 1;
                    is_outside || (is_data && count < last + 1 - first)
                }
            };
            if !is_safe {
                return Err(BookError::SplitsTable(table.name.clone()));
            }
        }
        Ok(())
    }

    /// Ссылки в неразобранной формуле остались бы прежними и указали не туда.
    pub(super) fn check_formulas(&self) -> Result<(), BookError> {
        for sheet in &self.sheets {
            for (cell, formula) in sheet.formulas() {
                let mut is_readable = true;
                formula.expr.visit(&mut |node| {
                    is_readable &= !matches!(node, Expr::Unparsed(_));
                });
                if !is_readable {
                    return Err(BookError::UnreadableFormula(CellKey::new(sheet.id, cell)));
                }
            }
        }
        Ok(())
    }

    /// Применяет преобразование ко всем формулам и именам. Возвращает те, у
    /// которых обратное преобразование дало бы другой результат.
    pub(super) fn rewrite(&mut self, change: Change, back: Change) -> Displaced {
        let mut displaced = Displaced::default();
        let update = |expr: &Expr, home: Home<'_>| {
            let updated = change(expr.clone(), home);
            let is_exact = updated == *expr || back(updated.clone(), home) == *expr;
            (updated, is_exact)
        };
        let mut updates = Vec::new();
        for sheet in &self.sheets {
            for (cell, formula) in sheet.formulas() {
                let home = Home::Cell(&sheet.name);
                let (updated, is_exact) =
                    deep(formula.source.len(), || update(&formula.expr, home));
                if updated == *formula.expr {
                    continue;
                }
                let key = CellKey::new(sheet.id, cell);
                if !is_exact {
                    displaced.cells.push((key, self.store_cell(key)));
                }
                let formula = Formula::from_expr(updated, formula.kind);
                updates.push((key, Arc::new(formula)));
            }
        }
        for (key, formula) in updates {
            if let Some(record) = self.record_mut(key) {
                record.content = Content::Formula(formula);
            }
        }
        let homes: Vec<String> = self
            .names
            .iter()
            .map(|name| {
                let scope = name.scope.and_then(|scope| self.sheet(scope));
                scope.map(|sheet| sheet.name.clone()).unwrap_or_default()
            })
            .collect();
        for (name, home) in self.names.iter_mut().zip(homes) {
            let (updated, is_exact) = update(&name.expr, Home::Name(&home));
            if updated == *name.expr {
                continue;
            }
            if !is_exact {
                displaced.names.push(name.clone());
            }
            name.replace(Formula::from_expr(updated, FormulaKind::Dynamic));
        }
        displaced
    }

    /// Формула, какой она станет после копирования в другую ячейку.
    pub fn formula_for(&self, from: CellKey, to: Cell) -> Option<Arc<Formula>> {
        let formula = self.formula(from)?;
        let rows = i64::from(to.row) - i64::from(from.cell.row);
        let columns = i64::from(to.column) - i64::from(from.cell.column);
        let expr = offset_references((*formula.expr).clone(), rows, columns);
        Some(Arc::new(Formula::from_expr(expr, formula.kind)))
    }
}

fn apply(expr: Expr, sheet: &str, home: Home<'_>, edit: StructureEdit) -> Expr {
    match home {
        Home::Cell(home) => restructure(expr, sheet, home, edit),
        Home::Name(home) => restructure_name(expr, sheet, home, edit),
    }
}
