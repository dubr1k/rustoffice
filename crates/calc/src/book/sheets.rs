//! Состав книги: добавление, копирование, удаление и порядок листов.

use std::sync::Arc;

use super::{Book, BookError, Content, DefinedName, Formula, FormulaKind, SheetData, Table};
use super::{Displaced, check_sheet_name};
use crate::address::{CellKey, Range, SheetId};
use crate::syntax::{Expr, SheetRemoval, remove_sheet, rename_sheet, rename_tables};

/// Лист вне книги вместе с именами и таблицами. Из него книга получает новый
/// лист, копию или возвращает удалённый.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct DetachedSheet {
    index: usize,
    data: SheetData,
    names: Vec<(usize, DefinedName)>,
    tables: Vec<(usize, Table)>,
    spills: Vec<(CellKey, Range)>,
    blocked: Vec<(CellKey, Range)>,
    /// Формулы других листов до удаления.
    displaced: Displaced,
}

impl DetachedSheet {
    pub fn id(&self) -> SheetId {
        self.data.id
    }

    pub fn index(&self) -> usize {
        self.index
    }

    pub fn name(&self) -> &str {
        &self.data.name
    }

    /// Таблицы, которые стоят на листе.
    pub fn table_names(&self) -> impl Iterator<Item = &str> {
        self.tables.iter().map(|(_, table)| table.name.as_str())
    }

    /// Формулы других листов, которые вернутся вместе с листом.
    pub fn displaced(&self) -> &Displaced {
        &self.displaced
    }

    /// Ставит лист на другое место списка.
    pub fn set_index(&mut self, index: usize) {
        self.index = index;
    }

    /// Даёт другое имя листу, которого ещё нет в книге: ссылок на него нет.
    pub fn set_name(&mut self, name: &str) {
        name.clone_into(&mut self.data.name);
    }
}

impl Book {
    fn check_new_name(&self, name: &str) -> Result<(), BookError> {
        check_sheet_name(name)?;
        match self.sheet_by_name(name) {
            Some(_) => Err(BookError::DuplicateSheet(name.into())),
            None => Ok(()),
        }
    }

    /// Новые листы получают номера из этого промежутка. Участники совместной
    /// работы берут разные и не занимают номера друг друга.
    pub fn number_sheets(&mut self, range: std::ops::Range<u32>) {
        let known = self.sheets.iter().map(|sheet| sheet.id.0);
        let last = known.filter(|id| range.contains(id)).max();
        let next = last.map_or(range.start, |last| last + 1);
        self.next_sheet = match range.contains(&self.next_sheet) {
            true => self.next_sheet.max(next),
            false => next,
        };
        self.sheet_range = range;
    }

    pub(super) fn meet_sheet(&mut self, id: SheetId) {
        if self.sheet_range.is_empty() || self.sheet_range.contains(&id.0) {
            self.next_sheet = self.next_sheet.max(id.0.saturating_add(1));
        }
    }

    /// Пустой лист с ещё не занятым номером.
    pub fn blank_sheet(&self, name: &str, index: usize) -> Result<DetachedSheet, BookError> {
        self.check_new_name(name)?;
        Ok(DetachedSheet {
            index,
            data: SheetData::new(SheetId(self.next_sheet), name),
            names: Vec::new(),
            tables: Vec::new(),
            spills: Vec::new(),
            blocked: Vec::new(),
            displaced: Displaced::default(),
        })
    }

    /// Копия листа. Имена листа относятся к копии, таблицы получают новые
    /// имена. Явные ссылки формул на исходный лист остаются на него.
    pub fn duplicate_sheet(
        &self,
        source: SheetId,
        name: &str,
        index: usize,
        tables: &[(String, String)],
    ) -> Result<DetachedSheet, BookError> {
        let mut copy = self.blank_sheet(name, index)?;
        let id = copy.data.id;
        let sheet = self.sheet(source).ok_or(BookError::UnknownSheet)?;
        copy.data = SheetData {
            id,
            name: name.to_owned(),
            ..sheet.clone()
        };
        if !tables.is_empty() {
            let columns = copy.data.columns.values_mut();
            for record in columns.flat_map(|rows| rows.values_mut()) {
                if let Content::Formula(formula) = &mut record.content {
                    let updated = rename_tables((*formula.expr).clone(), tables);
                    if updated != *formula.expr {
                        *formula = Arc::new(Formula::from_expr(updated, formula.kind));
                    }
                }
            }
        }
        for known in self.names.iter().filter(|n| n.scope == Some(source)) {
            let mut own = known.clone();
            let expr = rename_sheet((*known.expr).clone(), &sheet.name, name);
            let expr = rename_tables(expr, tables);
            own.scope = Some(id);
            own.replace(Formula::from_expr(expr, FormulaKind::Dynamic));
            copy.names.push((usize::MAX, own));
        }
        for table in self.tables.iter().filter(|table| table.sheet == source) {
            let Some((_, name)) = tables.iter().find(|(from, _)| *from == table.name) else {
                continue;
            };
            let own = Table {
                name: name.clone(),
                sheet: id,
                ..table.clone()
            };
            copy.tables.push((usize::MAX, own));
        }
        let areas = |known: &std::collections::HashMap<CellKey, Range>| {
            let own = known.iter().filter(|(key, _)| key.sheet == source);
            own.map(|(key, range)| (CellKey::new(id, key.cell), *range))
                .collect()
        };
        copy.spills = areas(&self.spills);
        copy.blocked = areas(&self.blocked);
        Ok(copy)
    }

    /// Ставит лист на его место в книге.
    pub fn attach_sheet(&mut self, sheet: &DetachedSheet) -> Result<(), BookError> {
        let id = sheet.data.id;
        self.check_new_name(&sheet.data.name)?;
        if self.sheet(id).is_some() {
            return Err(BookError::DuplicateSheet(sheet.data.name.clone()));
        }
        self.meet_sheet(id);
        let index = sheet.index.min(self.sheets.len());
        self.sheets.insert(index, sheet.data.clone());
        for (at, name) in &sheet.names {
            self.names.insert((*at).min(self.names.len()), name.clone());
        }
        for (at, table) in &sheet.tables {
            self.tables
                .insert((*at).min(self.tables.len()), table.clone());
        }
        self.spills.extend(sheet.spills.iter().copied());
        self.blocked.extend(sheet.blocked.iter().copied());
        self.rebuild();
        self.restore(&sheet.displaced, id)
    }

    /// Снимает лист с книги. С `breaks_references` ссылки на него становятся
    /// #REF!. Без этого формулы остаются прежними: так отменяют добавление.
    pub fn detach_sheet(
        &mut self,
        id: SheetId,
        breaks_references: bool,
    ) -> Result<(DetachedSheet, SheetRemoval), BookError> {
        let position = self.sheets.iter().position(|sheet| sheet.id == id);
        let index = position.ok_or(BookError::UnknownSheet)?;
        if breaks_references {
            self.check_formulas()?;
        }
        let mut gone = SheetRemoval {
            names: self.sheets.iter().map(|sheet| sheet.name.clone()).collect(),
            index,
            tables: Vec::new(),
        };
        let data = self.sheets.remove(index);
        let names = take(&mut self.names, |name| name.scope == Some(id));
        let tables = take(&mut self.tables, |table| table.sheet == id);
        gone.tables = tables.iter().map(|(_, t)| t.name.clone()).collect();
        let areas = |known: &mut std::collections::HashMap<CellKey, Range>| {
            let mut own: Vec<(CellKey, Range)> = Vec::new();
            known.retain(|key, range| {
                let stays = key.sheet != id;
                if !stays {
                    own.push((*key, *range));
                }
                stays
            });
            own.sort_unstable_by_key(|(key, _)| *key);
            own
        };
        let spills = areas(&mut self.spills);
        let blocked = areas(&mut self.blocked);
        let displaced = if breaks_references {
            // Обратного преобразования нет, поэтому запоминается каждая формула.
            self.rewrite(&|expr: Expr, _| remove_sheet(expr, &gone), &|expr, _| expr)
        } else {
            Displaced::default()
        };
        self.changed.retain(|key| key.sheet != id);
        self.rebuild();
        let sheet = DetachedSheet {
            index,
            data,
            names,
            tables,
            spills,
            blocked,
            displaced,
        };
        Ok((sheet, gone))
    }

    /// Переставляет лист и возвращает его прежнее место.
    pub fn move_sheet(&mut self, id: SheetId, to: usize) -> Result<usize, BookError> {
        let position = self.sheets.iter().position(|sheet| sheet.id == id);
        let from = position.ok_or(BookError::UnknownSheet)?;
        let sheet = self.sheets.remove(from);
        self.sheets.insert(to.min(self.sheets.len()), sheet);
        self.rebuild();
        Ok(from)
    }

    /// Добавляет лист с заданным номером. Адаптер файла сохраняет так номера
    /// листов книги, которая уже открыта.
    pub fn add_sheet_as(&mut self, id: SheetId, name: &str) -> Result<(), BookError> {
        let mut sheet = self.blank_sheet(name, self.sheets.len())?;
        sheet.data.id = id;
        self.attach_sheet(&sheet)
    }
}

/// Забирает подходящие элементы вместе с их местами.
fn take<T>(list: &mut Vec<T>, wanted: impl Fn(&T) -> bool) -> Vec<(usize, T)> {
    let (own, rest): (Vec<_>, Vec<_>) = std::mem::take(list)
        .into_iter()
        .enumerate()
        .partition(|(_, item)| wanted(item));
    list.extend(rest.into_iter().map(|(_, item)| item));
    own
}
