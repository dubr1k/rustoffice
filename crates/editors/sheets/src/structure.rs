//! Вставка и удаление строк и столбцов, переименование листов и журнал
//! изменений структуры.
//!
//! Книга помнит эти изменения по порядку: адаптер файла повторяет их в
//! исходных частях, прежде чем сравнивать ячейки.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use ro_calc::syntax::{self, Expr, SheetRemoval, StructureEdit};
use ro_calc::{Cell, CellKey, Displaced, Range, SheetId};
use ro_i18n::Phrase;

use crate::anchors::{move_chart, move_split};
use crate::commands::MAX_CELLS;
use crate::linked::Linked;
use crate::{EditError, Operation, Selection, SheetLayout, SheetsTransaction, StyleId, Workbook};

const RENAME: Phrase = Phrase::new("Имя листа", "Rename sheet");

fn label(edit: StructureEdit) -> Phrase {
    match edit {
        StructureEdit::InsertRows { .. } => Phrase::new("Вставка строк", "Insert rows"),
        StructureEdit::DeleteRows { .. } => Phrase::new("Удаление строк", "Delete rows"),
        StructureEdit::InsertColumns { .. } => Phrase::new("Вставка столбцов", "Insert columns"),
        StructureEdit::DeleteColumns { .. } => Phrase::new("Удаление столбцов", "Delete columns"),
    }
}

/// Изменение структуры после открытия файла.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum StructureChange {
    Cells {
        sheet: SheetId,
        /// Имя листа на момент правки.
        name: String,
        edit: StructureEdit,
    },
    Rename {
        sheet: SheetId,
        from: String,
        to: String,
    },
    /// Перестановка строк. Ячейки и объединения запишет обычное сравнение,
    /// а примечания и гиперссылки переставляет адаптер файла.
    Sort {
        sheet: SheetId,
        range: Range,
        /// Какая из прежних строк диапазона встала на каждое место.
        order: Arc<[u32]>,
    },
    Add {
        sheet: SheetId,
        name: String,
        index: usize,
    },
    Copy {
        sheet: SheetId,
        name: String,
        index: usize,
        source: SheetId,
        /// Прежние и новые имена таблиц.
        tables: Vec<(String, String)>,
    },
    Delete {
        sheet: SheetId,
        gone: SheetRemoval,
    },
    Move {
        sheet: SheetId,
        to: usize,
    },
}

/// Место ячейки до сортировки.
fn before_sort(cell: Cell, range: &Range, order: &[u32]) -> Cell {
    if !range.contains(cell) {
        return cell;
    }
    let from = order[(cell.row - range.start.row) as usize];
    Cell::new(range.start.row + from, cell.column)
}

impl StructureChange {
    /// Обновляет ссылки выражения, которое стоит на листе `home`.
    pub fn rewrite(&self, expr: Expr, home: &str) -> Expr {
        match self {
            Self::Cells { name, edit, .. } => syntax::restructure(expr, name, home, *edit),
            Self::Rename { from, to, .. } => syntax::rename_sheet(expr, from, to),
            Self::Delete { gone, .. } => syntax::remove_sheet(expr, gone),
            Self::Sort { .. } | Self::Add { .. } | Self::Copy { .. } | Self::Move { .. } => expr,
        }
    }

    /// То же для выражения имени: его относительные ссылки остаются прежними.
    pub fn rewrite_name(&self, expr: Expr, home: &str) -> Expr {
        match self {
            Self::Cells { name, edit, .. } => syntax::restructure_name(expr, name, home, *edit),
            _ => self.rewrite(expr, home),
        }
    }
}

/// Почему структуру листа или его имя нельзя менять. Причину находит адаптер
/// файла: незнакомый объект указал бы не на те ячейки.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct StructureLock {
    /// `None` относится ко всей книге.
    pub sheet: Option<SheetId>,
    pub scope: LockScope,
    pub reason: Phrase,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum LockScope {
    /// Строки и столбцы.
    Cells,
    Names,
    /// Состав, порядок и видимость листов.
    Sheets,
    /// Копирование этого листа.
    Copy,
    /// Удаление этого листа.
    Remove,
    Everything,
}

/// Оформление до правки, которое обратная правка не восстановит.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Removed {
    /// Имя листа, когда его правили.
    pub(crate) name: String,
    pub(crate) cells: Displaced,
    lost: Lost,
    merged: Vec<Range>,
    frozen: Cell,
    print: crate::PrintSetup,
    linked: Linked,
}

/// Форматы удалённых ячеек и свойства удалённых строк или столбцов.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Lost {
    styles: Vec<(Cell, StyleId)>,
    lines: Lines,
}

/// Свойства удалённых строк или столбцов.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
struct Lines {
    sizes: BTreeMap<u32, f64>,
    styles: BTreeMap<u32, StyleId>,
    hidden: BTreeSet<u32>,
}

impl Workbook {
    /// Изменения структуры с момента открытия, по порядку.
    pub fn structure(&self) -> &[StructureChange] {
        &self.structure
    }

    pub fn structure_lock(&self, sheet: SheetId, scope: LockScope) -> Option<Phrase> {
        let applies = |lock: &&StructureLock| {
            lock.sheet.is_none_or(|known| known == sheet)
                && (lock.scope == scope || lock.scope == LockScope::Everything)
        };
        let known = self.locks.iter().find(applies).map(|lock| lock.reason);
        let is_listed = matches!(
            scope,
            LockScope::Names | LockScope::Sheets | LockScope::Copy | LockScope::Remove
        );
        let protection = self.protection.as_ref().filter(|_| is_listed);
        known
            .or_else(|| protection.map(|_| crate::protection::STRUCTURE))
            .or_else(|| self.pivot_lock(sheet, scope))
    }

    /// Сводные помнят место на листе и лист с данными.
    fn pivot_lock(&self, sheet: SheetId, scope: LockScope) -> Option<Phrase> {
        let own = self.layout(sheet).is_some_and(|l| !l.pivots.is_empty());
        if own && matches!(scope, LockScope::Cells | LockScope::Copy) {
            return Some(crate::pivot::PIVOT);
        }
        let has_slicer = !self.slicers_on(sheet).is_empty();
        if has_slicer && matches!(scope, LockScope::Remove | LockScope::Copy) {
            return Some(crate::slicer::SLICER);
        }
        let mut pivots = self.pivots().filter(|(home, _)| *home != sheet);
        let is_source = pivots.any(|(_, pivot)| {
            let place = self.pivot_source(&pivot.source);
            place.is_some_and(|(source, _)| source == sheet)
        });
        (is_source && scope == LockScope::Remove).then_some(crate::pivot::PIVOT_SOURCE)
    }

    /// Где ячейка стояла в более ранней копии этой книги. `None`, если её там
    /// ещё не было.
    pub fn place_before(&self, earlier: &Self, key: CellKey) -> Option<CellKey> {
        let since = self.structure.get(earlier.structure.len()..)?;
        let mut changes = since.iter().rev();
        let cell = changes.try_fold(key.cell, |cell, change| match change {
            StructureChange::Cells { sheet, edit, .. } if *sheet == key.sheet => {
                edit.inverse().cell(cell)
            }
            StructureChange::Sort {
                sheet,
                range,
                order,
            } if *sheet == key.sheet => Some(before_sort(cell, range, order)),
            StructureChange::Add { sheet, .. } | StructureChange::Copy { sheet, .. }
                if *sheet == key.sheet =>
            {
                None
            }
            _ => Some(cell),
        })?;
        Some(CellKey::new(key.sheet, cell))
    }

    /// Вставляет или удаляет строки и столбцы. Новые получают оформление
    /// соседей сверху или слева.
    pub fn edit_structure(
        &self,
        sheet: SheetId,
        edit: StructureEdit,
    ) -> Result<SheetsTransaction, EditError> {
        let mut operations = vec![Operation::Restructure {
            sheet,
            edit,
            undo: None,
        }];
        if edit.is_insertion()
            && let Some(layout) = self.layout(sheet)
        {
            inherit(layout, edit, &mut operations)?;
        }
        let (at, count) = edit.span();
        let last = at.saturating_add(count.saturating_sub(1));
        let (active, anchor) = if edit.is_rows() {
            (Cell::new(at, 0), Cell::new(last, 0))
        } else {
            (Cell::new(0, at), Cell::new(0, last))
        };
        // После вставки выделены новые строки, после удаления — место удалённых.
        let anchor = if edit.is_insertion() { anchor } else { active };
        Ok(
            SheetsTransaction::new(label(edit), operations).select(Selection {
                sheet,
                active,
                anchor,
            }),
        )
    }

    pub fn rename_sheet(&self, sheet: SheetId, name: &str) -> SheetsTransaction {
        let operation = Operation::RenameSheet {
            sheet,
            name: name.trim().to_owned(),
            undo: None,
        };
        SheetsTransaction::single(RENAME, operation)
    }

    pub(crate) fn apply_structure(
        &mut self,
        sheet: SheetId,
        edit: StructureEdit,
        undo: Option<&Removed>,
    ) -> Result<Operation, EditError> {
        if self
            .layout(sheet)
            .is_some_and(|layout| layout.filter.is_some())
        {
            return Err(EditError::Locked(crate::filter::ACTIVE));
        }
        if let Some(reason) = self.structure_lock(sheet, LockScope::Cells) {
            return Err(EditError::Locked(reason));
        }
        let name = self.sheet_name(sheet)?;
        let linked = self.linked();
        let cells = self.book.restructure(sheet, edit)?;
        let change = StructureChange::Cells {
            sheet,
            name: name.clone(),
            edit,
        };
        self.rewrite_linked(&change);
        let inverse = edit.inverse();
        let layout = self.sheet_layout(sheet)?;
        let mut removed = Removed {
            name,
            cells,
            lost: Lost::default(),
            merged: layout.merged.clone(),
            frozen: layout.frozen,
            print: layout.print.clone(),
            linked,
        };
        move_layout(layout, edit, &mut removed.lost);
        let undo = match undo {
            None => {
                self.structure.push(change);
                Some(Box::new(removed))
            }
            Some(undo) => {
                self.structure.pop();
                self.book.restore(&undo.cells, sheet)?;
                let layout = self.sheet_layout(sheet)?;
                restore_layout(layout, edit, undo);
                self.restore_linked(&undo.linked);
                None
            }
        };
        Ok(Operation::Restructure {
            sheet,
            edit: inverse,
            undo,
        })
    }

    pub(crate) fn apply_name(
        &mut self,
        sheet: SheetId,
        name: &str,
        undo: Option<&Renamed>,
    ) -> Result<Operation, EditError> {
        if let Some(reason) = self.structure_lock(sheet, LockScope::Names) {
            return Err(EditError::Locked(reason));
        }
        let from = self.sheet_name(sheet)?;
        let linked = self.linked();
        let cells = self.book.rename_sheet(sheet, name)?;
        let change = StructureChange::Rename {
            sheet,
            from: from.clone(),
            to: name.to_owned(),
        };
        self.rewrite_linked(&change);
        let undo = match undo {
            None => {
                self.structure.push(change);
                Some(Box::new(Renamed { cells, linked }))
            }
            Some(undo) => {
                self.structure.pop();
                self.book.restore(&undo.cells, sheet)?;
                self.restore_linked(&undo.linked);
                None
            }
        };
        Ok(Operation::RenameSheet {
            sheet,
            name: from,
            undo,
        })
    }

    fn sheet_name(&self, sheet: SheetId) -> Result<String, EditError> {
        let data = self.book.sheet(sheet);
        data.map(|data| data.name.clone())
            .ok_or(EditError::Book(ro_calc::BookError::UnknownSheet))
    }
}

/// Диаграммы, правила и формулы, какими они были до переименования.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Renamed {
    pub(crate) cells: Displaced,
    linked: Linked,
}

/// Оформление соседней строки или столбца для новых ячеек.
fn inherit(
    layout: &SheetLayout,
    edit: StructureEdit,
    operations: &mut Vec<Operation>,
) -> Result<(), EditError> {
    let (at, count) = edit.span();
    let Some(source) = at.checked_sub(1) else {
        return Ok(());
    };
    let is_rows = edit.is_rows();
    let styled = layout.styles.iter().filter(|(cell, _)| match is_rows {
        true => cell.row == source,
        false => cell.column == source,
    });
    let styled: Vec<(Cell, StyleId)> = styled.map(|(cell, style)| (*cell, *style)).collect();
    if styled.len() as u64 * u64::from(count) > MAX_CELLS {
        let last = Cell::new(at.saturating_add(count), 0);
        return Err(EditError::TooManyCells(Range::new(Cell::new(at, 0), last)));
    }
    for line in at..at.saturating_add(count) {
        for (cell, style) in &styled {
            let cell = match is_rows {
                true => Cell::new(line, cell.column),
                false => Cell::new(cell.row, line),
            };
            operations.push(Operation::SetStyle {
                key: CellKey::new(layout.id, cell),
                style: Some(*style),
            });
        }
        if !is_rows && let Some(width) = layout.widths.get(&source) {
            operations.push(Operation::SetWidth {
                sheet: layout.id,
                column: line,
                width: Some(*width),
            });
        }
    }
    Ok(())
}

/// Переносит свойства строк или столбцов, потерянные складывает в `lost`.
fn move_lines<T>(lines: &mut BTreeMap<u32, T>, edit: StructureEdit, lost: &mut BTreeMap<u32, T>) {
    for (index, value) in std::mem::take(lines) {
        match edit.index(index) {
            Some(moved) => lines.insert(moved, value),
            None => lost.insert(index, value),
        };
    }
}

pub(crate) fn move_layout(layout: &mut SheetLayout, edit: StructureEdit, removed: &mut Lost) {
    for (cell, style) in std::mem::take(&mut layout.styles) {
        match edit.cell(cell) {
            Some(moved) => {
                layout.styles.insert(moved, style);
            }
            None => removed.styles.push((cell, style)),
        }
    }
    let lost = &mut removed.lines;
    if edit.is_rows() {
        move_lines(&mut layout.heights, edit, &mut lost.sizes);
        move_lines(&mut layout.row_styles, edit, &mut lost.styles);
    } else {
        move_lines(&mut layout.widths, edit, &mut lost.sizes);
        move_lines(&mut layout.column_styles, edit, &mut lost.styles);
        for column in std::mem::take(&mut layout.hidden_columns) {
            match edit.index(column) {
                Some(moved) => layout.hidden_columns.insert(moved),
                None => lost.hidden.insert(column),
            };
        }
    }
    layout.merged = layout
        .merged
        .iter()
        .filter_map(|range| edit.range(*range))
        .filter(|range| !range.is_single())
        .collect();
    let frozen = match edit.is_rows() {
        true => &mut layout.frozen.row,
        false => &mut layout.frozen.column,
    };
    *frozen = move_split(*frozen, edit);
    layout.print.follow(edit);
    for chart in &mut layout.charts {
        move_chart(chart, edit);
    }
}

fn restore_layout(layout: &mut SheetLayout, edit: StructureEdit, undo: &Removed) {
    layout.styles.extend(undo.lost.styles.iter().copied());
    let Lines {
        sizes,
        styles,
        hidden,
    } = undo.lost.lines.clone();
    if edit.is_rows() {
        layout.heights.extend(sizes);
        layout.row_styles.extend(styles);
    } else {
        layout.widths.extend(sizes);
        layout.column_styles.extend(styles);
        layout.hidden_columns.extend(hidden);
    }
    layout.merged.clone_from(&undo.merged);
    layout.frozen = undo.frozen;
    layout.print.clone_from(&undo.print);
}
