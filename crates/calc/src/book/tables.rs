//! Создание, изменение и удаление таблиц вместе со ссылками на них.

use std::sync::Arc;

use ro_i18n::Phrase;

use super::cells::deep;
use super::names::{is_valid_name, same_name};
use super::{Book, BookError, Content, DefinedName, Formula, FormulaKind, StoredCell, Table};
use crate::address::{Area, Cell, CellKey, MAX_COLUMNS, MAX_ROWS};
use crate::syntax::{Axis, Corner, Expr, RangeRef, SheetSpec, StructuredItem, StructuredRef};

/// Что вернёт таблицу и ссылки на неё в прежнее состояние.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TableUndo {
    /// Место таблицы среди остальных и её прежний вид.
    previous: Option<(usize, Table)>,
    current: Option<String>,
    cells: Vec<(CellKey, StoredCell)>,
    names: Vec<DefinedName>,
}

impl TableUndo {
    pub fn previous(&self) -> Option<&Table> {
        self.previous.as_ref().map(|(_, table)| table)
    }
}

/// Где стоит выражение: в ячейке или в имени книги.
type Place = Option<CellKey>;

impl Book {
    pub fn table(&self, name: &str) -> Option<&Table> {
        self.tables
            .iter()
            .find(|table| same_name(&table.name, name))
    }

    /// Таблица, в которую входит ячейка.
    pub fn table_at(&self, key: CellKey) -> Option<&Table> {
        let mut tables = self.tables.iter();
        tables.find(|table| table.sheet == key.sheet && table.range.contains(key.cell))
    }

    /// Свободно ли имя для новой таблицы.
    pub fn is_free_name(&self, name: &str) -> bool {
        is_valid_name(name)
            && self.table(name).is_none()
            && !self.names.iter().any(|known| same_name(&known.name, name))
    }

    /// Добавляет таблицу, меняет прежнюю с именем `known` или, без `table`,
    /// превращает её в обычный диапазон. Ссылки следуют за таблицей и её
    /// столбцами, ссылки на исчезнувший столбец становятся #REF!.
    pub fn change_table(
        &mut self,
        known: Option<&str>,
        table: Option<Table>,
    ) -> Result<TableUndo, BookError> {
        let index = match known {
            Some(name) => {
                let mut tables = self.tables.iter();
                let index = tables.position(|table| same_name(&table.name, name));
                Some(index.ok_or_else(|| BookError::InvalidName(name.into()))?)
            }
            None => None,
        };
        if let Some(table) = &table {
            self.check_table(table, index)?;
        }
        let previous = index.map(|index| (index, self.tables[index].clone()));
        let mut undo = TableUndo {
            current: table.as_ref().map(|table| table.name.clone()),
            previous,
            cells: Vec::new(),
            names: Vec::new(),
        };
        if let Some((_, old)) = undo.previous.clone() {
            self.check_formulas()?;
            self.follow_table(&old, table.as_ref(), &mut undo);
        }
        match (index, table) {
            (Some(index), Some(table)) => self.tables[index] = table,
            (Some(index), None) => {
                self.tables.remove(index);
            }
            (None, Some(table)) => self.tables.push(table),
            (None, None) => {}
        }
        self.rebuild();
        Ok(undo)
    }

    /// Отменяет [`Self::change_table`] и возвращает таблицу, которая была до
    /// отмены.
    pub fn restore_table(&mut self, undo: &TableUndo) -> Result<Option<Table>, BookError> {
        let current = match &undo.current {
            Some(name) => {
                let mut tables = self.tables.iter();
                let index = tables.position(|table| same_name(&table.name, name));
                let index = index.ok_or_else(|| BookError::InvalidName(name.clone()))?;
                Some(self.tables.remove(index))
            }
            None => None,
        };
        if let Some((index, table)) = &undo.previous {
            let index = (*index).min(self.tables.len());
            self.tables.insert(index, table.clone());
        }
        for name in &undo.names {
            let same = |known: &&mut DefinedName| {
                known.scope == name.scope && same_name(&known.name, &name.name)
            };
            if let Some(known) = self.names.iter_mut().find(same) {
                known.clone_from(name);
            }
        }
        self.rebuild();
        for (key, stored) in &undo.cells {
            self.restore_cell(*key, stored.clone())?;
        }
        Ok(current)
    }

    /// Формула ячейки таблицы с именем этой таблицы: в файле ссылка без имени
    /// недопустима.
    pub fn with_table_name(&self, formula: Arc<Formula>, key: CellKey) -> Arc<Formula> {
        let Some(table) = self.table_at(key) else {
            return formula;
        };
        let expr = (*formula.expr).clone();
        let updated = expr.clone().transform(&mut |node| match node {
            Expr::Structured(reference)
                if reference.table.is_none() && is_own(&reference, table) =>
            {
                Expr::Structured(StructuredRef {
                    table: Some(table.name.clone()),
                    ..reference
                })
            }
            other => other,
        });
        match updated == expr {
            true => formula,
            false => Arc::new(Formula::from_expr(updated, formula.kind)),
        }
    }

    fn check_table(&self, table: &Table, index: Option<usize>) -> Result<(), BookError> {
        let refuse = |russian, english| Err(BookError::Table(Phrase::new(russian, english)));
        self.sheet(table.sheet).ok_or(BookError::UnknownSheet)?;
        let others = || {
            let all = self.tables.iter().enumerate();
            all.filter(move |(at, _)| Some(*at) != index)
                .map(|(_, table)| table)
        };
        if !is_valid_name(&table.name) {
            return Err(BookError::InvalidName(table.name.clone()));
        }
        if others().any(|known| same_name(&known.name, &table.name))
            || self
                .names
                .iter()
                .any(|known| same_name(&known.name, &table.name))
        {
            return refuse(
                "таблица или имя с таким названием уже есть",
                "a table or a name with this title already exists",
            );
        }
        let range = table.range;
        if range.end.row >= MAX_ROWS || range.end.column >= MAX_COLUMNS {
            return Err(BookError::OutOfSheet);
        }
        let service = u32::from(table.has_header) + u32::from(table.has_totals);
        if range.rows() <= service {
            return refuse(
                "в таблице должна быть хотя бы одна строка данных",
                "a table needs at least one data row",
            );
        }
        let is_over = |known: &Table| {
            known.sheet == table.sheet && known.range.intersection(&range).is_some()
        };
        if others().any(is_over) {
            return refuse("таблицы не могут пересекаться", "tables cannot overlap");
        }
        let names = table.columns.iter().map(|column| &column.name);
        let mut used = std::collections::HashSet::new();
        let is_fine = names
            .into_iter()
            .all(|name| !name.is_empty() && used.insert(name.to_lowercase()));
        if !is_fine || table.columns.len() as u64 != u64::from(range.columns()) {
            return refuse(
                "у каждого столбца таблицы должно быть своё название",
                "every table column needs its own name",
            );
        }
        Ok(())
    }

    /// Обновляет формулы и имена вслед за таблицей.
    fn follow_table(&mut self, old: &Table, new: Option<&Table>, undo: &mut TableUndo) {
        let mut updates = Vec::new();
        for sheet in &self.sheets {
            for (cell, formula) in sheet.formulas() {
                let key = CellKey::new(sheet.id, cell);
                let updated = deep(formula.source.len(), || {
                    self.follow(&formula.expr, Some(key), old, new)
                });
                if updated != *formula.expr {
                    let formula = Formula::from_expr(updated, formula.kind);
                    updates.push((key, Arc::new(formula)));
                }
            }
        }
        let mut names = Vec::new();
        for (index, name) in self.names.iter().enumerate() {
            let updated = self.follow(&name.expr, None, old, new);
            if updated != *name.expr {
                names.push((index, Formula::from_expr(updated, FormulaKind::Dynamic)));
            }
        }
        for (key, formula) in updates {
            undo.cells.push((key, self.store_cell(key)));
            if let Some(record) = self.record_mut(key) {
                record.content = Content::Formula(formula);
            }
        }
        for (index, formula) in names {
            undo.names.push(self.names[index].clone());
            self.names[index].replace(formula);
        }
    }

    fn follow(&self, expr: &Expr, place: Place, old: &Table, new: Option<&Table>) -> Expr {
        expr.clone().transform(&mut |node| {
            let Expr::Structured(reference) = node else {
                return node;
            };
            let is_here = match &reference.table {
                Some(name) => same_name(name, &old.name),
                None => {
                    let is_inside = place
                        .is_some_and(|key| key.sheet == old.sheet && old.range.contains(key.cell));
                    is_inside && is_own(&reference, old)
                }
            };
            if !is_here {
                return Expr::Structured(reference);
            }
            let updated = match new {
                Some(new) => moved(&reference, old, new).map(Expr::Structured),
                None => self.plain(&reference, place, old),
            };
            updated.unwrap_or(Expr::BrokenReference(None))
        })
    }

    /// Обычная ссылка на те же ячейки. «Эта строка» следует за формулой при
    /// копировании, остальное закреплено.
    fn plain(&self, reference: &StructuredRef, place: Place, table: &Table) -> Option<Expr> {
        let home = place.unwrap_or(CellKey::new(table.sheet, table.range.start));
        let Area { sheet, range } = self.resolve_structured(reference, home).ok()?;
        let is_row = reference.items.contains(&StructuredItem::ThisRow);
        let corner = |cell: Cell| Corner {
            row: Some(Axis {
                index: cell.row,
                absolute: !is_row,
            }),
            column: Some(Axis {
                index: cell.column,
                absolute: true,
            }),
        };
        let is_near = place.is_some_and(|key| key.sheet == sheet);
        let name = self.sheet(sheet).map(|sheet| sheet.name.clone())?;
        Some(Expr::Reference(RangeRef {
            sheets: (!is_near).then_some(SheetSpec {
                book: None,
                first: name,
                last: None,
            }),
            start: corner(range.start),
            end: (!range.is_single()).then(|| corner(range.end)),
        }))
    }
}

/// Относится ли ссылка без имени к таблице. В LAMBDA так же записан
/// необязательный параметр, но столбца с его именем в таблице нет.
fn is_own(reference: &StructuredRef, table: &Table) -> bool {
    let has = |name: &String| {
        let mut columns = table.columns.iter();
        columns.any(|column| same_name(&column.name, name))
    };
    match &reference.columns {
        Some((first, last)) => has(first) && last.as_ref().is_none_or(has),
        None => !reference.items.is_empty(),
    }
}

/// Правка таблицы, за которой следуют формулы вне ячеек.
#[derive(Debug, Clone, PartialEq)]
pub struct TableChange {
    pub old: Table,
    /// `None` — таблица стала обычным диапазоном.
    pub new: Option<Table>,
}

/// Формула описания таблицы после правок. `home` — прежнее имя таблицы, к
/// которой относятся ссылки без имени. `None` — ссылаться больше не на что.
pub fn follow_tables(expr: &Expr, changes: &[TableChange], home: &str) -> Option<Expr> {
    let mut is_lost = false;
    let updated = expr.clone().transform(&mut |node| {
        let Expr::Structured(reference) = node else {
            return node;
        };
        let name = reference.table.as_deref().unwrap_or(home);
        let mut known = changes.iter();
        let Some(change) = known.find(|change| same_name(&change.old.name, name)) else {
            return Expr::Structured(reference);
        };
        let new = change.new.as_ref();
        match new.and_then(|new| moved(&reference, &change.old, new)) {
            Some(updated) => Expr::Structured(updated),
            None => {
                is_lost = true;
                Expr::BrokenReference(None)
            }
        }
    });
    (!is_lost).then_some(updated)
}

/// Та же ссылка после правки таблицы. `None` — столбца или строки уже нет.
fn moved(reference: &StructuredRef, old: &Table, new: &Table) -> Option<StructuredRef> {
    let column = |name: &String| {
        let mut columns = old.columns.iter();
        let Some(index) = columns.position(|column| same_name(&column.name, name)) else {
            // Неизвестный столбец остаётся ошибкой формулы.
            return Some(name.clone());
        };
        let place = old.range.start.column + index as u32;
        let index = place.checked_sub(new.range.start.column)?;
        new.columns
            .get(index as usize)
            .map(|column| column.name.clone())
    };
    let columns = match &reference.columns {
        Some((first, last)) => {
            let last = match last {
                Some(last) => Some(column(last)?),
                None => None,
            };
            Some((column(first)?, last))
        }
        None => None,
    };
    let is_lost = |item: &StructuredItem| match item {
        StructuredItem::Headers => old.has_header && !new.has_header,
        StructuredItem::Totals => old.has_totals && !new.has_totals,
        _ => false,
    };
    (!reference.items.iter().any(is_lost)).then(|| StructuredRef {
        table: reference.table.as_ref().map(|_| new.name.clone()),
        items: reference.items.clone(),
        columns,
    })
}
