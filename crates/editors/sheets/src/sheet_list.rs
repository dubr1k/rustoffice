//! Листы книги: добавить, скопировать, удалить, переставить и скрыть.

use ro_calc::syntax::rename_tables;
use ro_calc::{BookError, Cell, CellKey, DetachedSheet, SheetId};
use ro_i18n::Phrase;

use crate::linked::{Linked, follow_rules};
use crate::{
    ChartId, ChartObject, EditError, LockScope, Operation, Selection, SheetLayout, SheetVisibility,
    SheetsTransaction, SortBarrier, StructureChange, StructureLock, Workbook, rewrite_formula,
};

/// Наибольшая длина имени листа в Excel.
const MAX_NAME: usize = 31;

/// Лист вместе с оформлением и всем, что вернётся в книгу вместе с ним.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SheetContent {
    sheet: DetachedSheet,
    layout: SheetLayout,
    locks: Vec<StructureLock>,
    barriers: Vec<SortBarrier>,
    /// Диаграммы и правила других листов до удаления.
    linked: Linked,
    /// Запись журнала. `None` у отмены удаления: она снимает последнюю.
    change: Option<StructureChange>,
}

impl SheetContent {
    pub(crate) fn name(&self) -> &str {
        self.sheet.name()
    }

    pub(crate) fn index(&self) -> usize {
        self.sheet.index()
    }

    pub(crate) fn tables(&self) -> Vec<String> {
        self.sheet.table_names().map(str::to_owned).collect()
    }

    /// Возвращает удалённый лист вместе с прежними ссылками на него.
    pub(crate) fn returns(&self) -> bool {
        self.change.is_none()
    }

    pub(crate) fn displaced(&self) -> &ro_calc::Displaced {
        self.sheet.displaced()
    }

    /// Есть ли на листе содержимое, которое ссылается на другие листы.
    pub(crate) fn has_references(&self) -> bool {
        !matches!(self.change, Some(StructureChange::Add { .. }))
    }

    /// Ставит лист на другое место списка.
    pub(crate) fn place(&mut self, to: usize) {
        self.sheet.set_index(to);
        if let Some(StructureChange::Add { index, .. } | StructureChange::Copy { index, .. }) =
            &mut self.change
        {
            *index = to;
        }
    }

    /// Даёт листу другое имя: прежнее успел занять другой участник. Номер
    /// листа не повторяется, поэтому и новое имя свободно.
    pub(crate) fn rename(&mut self) {
        let id = self.sheet.id().0;
        let tail = format!(" ({id})");
        let room = MAX_NAME - tail.encode_utf16().count();
        let mut taken = 0;
        let start = self.sheet.name().chars().take_while(|own| {
            taken += own.len_utf16();
            taken <= room
        });
        let next = start.collect::<String>() + &tail;
        self.sheet.set_name(&next);
        if let Some(StructureChange::Add { name, .. } | StructureChange::Copy { name, .. }) =
            &mut self.change
        {
            *name = next;
        }
    }
}

impl Workbook {
    fn ends(&self) -> usize {
        self.layouts.len()
    }

    /// Место листа среди всех листов книги, включая скрытые.
    pub fn sheet_index(&self, sheet: SheetId) -> Option<usize> {
        self.layouts.iter().position(|layout| layout.id == sheet)
    }

    fn is_visible(&self, sheet: SheetId) -> bool {
        self.layout(sheet)
            .is_some_and(|layout| layout.visibility == SheetVisibility::Visible)
    }

    /// Видимый лист, который покажут вместо этого: следующий или предыдущий.
    fn neighbour(&self, sheet: SheetId) -> Result<SheetId, EditError> {
        let index = self.sheet_index(sheet).ok_or(BookError::UnknownSheet)?;
        let visible = |layout: &&SheetLayout| layout.visibility == SheetVisibility::Visible;
        let after = self.layouts[index + 1..].iter().find(visible);
        let before = || self.layouts[..index].iter().rev().find(visible);
        after
            .or_else(before)
            .map(|layout| layout.id)
            .ok_or(EditError::LastSheet)
    }

    fn check_lock(&self, sheet: SheetId, scope: LockScope) -> Result<(), EditError> {
        match self.structure_lock(sheet, scope) {
            Some(reason) => Err(EditError::Locked(reason)),
            None => Ok(()),
        }
    }

    /// Можно ли менять состав книги.
    fn check_list(&self) -> Result<(), EditError> {
        let anywhere = self.locks.iter().find(|lock| {
            lock.sheet.is_none() && matches!(lock.scope, LockScope::Sheets | LockScope::Everything)
        });
        match anywhere.map(|lock| lock.reason) {
            Some(reason) => Err(EditError::Locked(reason)),
            None if self.protection.is_some() => {
                Err(EditError::Locked(crate::protection::STRUCTURE))
            }
            None => Ok(()),
        }
    }

    /// Свободное имя вида «Лист4».
    pub(crate) fn free_name(&self) -> String {
        let base = self.book.environment.language.pick("Лист", "Sheet");
        (self.layouts.len() + 1..)
            .map(|number| format!("{base}{number}"))
            .find(|name| self.book.sheet_by_name(name).is_none())
            .unwrap_or_default()
    }

    /// Имя копии: «Итоги (2)». Длинное имя укорачивается под номер.
    fn copy_name(&self, name: &str) -> String {
        (2..)
            .map(|number| {
                let tail = format!(" ({number})");
                let room = MAX_NAME - tail.chars().count();
                let head: String = name.chars().take(room).collect();
                head.trim_end().to_owned() + &tail
            })
            .find(|name| self.book.sheet_by_name(name).is_none())
            .unwrap_or_default()
    }

    /// Имена таблиц копии: «Продажи» становится «Продажи2».
    fn table_names(&self, sheet: SheetId) -> Vec<(String, String)> {
        let lower = |name: &str| name.to_lowercase();
        let tables = self.book.tables().iter().map(|table| lower(&table.name));
        let names = self.book.names().iter().map(|name| lower(&name.name));
        let mut used: std::collections::HashSet<String> = tables.chain(names).collect();
        let own = self.book.tables().iter().filter(|t| t.sheet == sheet);
        own.map(|table| {
            let base = table.name.trim_end_matches(|c: char| c.is_ascii_digit());
            let name = (2..)
                .map(|number| format!("{base}{number}"))
                .find(|name| used.insert(lower(name)))
                .unwrap_or_default();
            (table.name.clone(), name)
        })
        .collect()
    }

    /// Новый пустой лист после `after` или в конце книги.
    pub fn add_sheet(
        &self,
        name: Option<&str>,
        after: Option<SheetId>,
    ) -> Result<SheetsTransaction, EditError> {
        self.check_list()?;
        let index = after.and_then(|sheet| self.sheet_index(sheet));
        let index = index.map_or(self.ends(), |index| index + 1);
        let name = name.map_or_else(|| self.free_name(), |name| name.trim().to_owned());
        let sheet = self.book.blank_sheet(&name, index)?;
        let id = sheet.id();
        let content = SheetContent {
            layout: SheetLayout::new(id),
            locks: Vec::new(),
            barriers: Vec::new(),
            linked: Linked::default(),
            change: Some(StructureChange::Add {
                sheet: id,
                name,
                index,
            }),
            sheet,
        };
        Ok(attach(Phrase::new("Новый лист", "New sheet"), content))
    }

    /// Копия листа сразу за ним.
    pub fn copy_sheet(
        &self,
        source: SheetId,
        name: Option<&str>,
    ) -> Result<SheetsTransaction, EditError> {
        self.check_list()?;
        self.check_lock(source, LockScope::Copy)?;
        let index = self.sheet_index(source).ok_or(BookError::UnknownSheet)? + 1;
        let from = self.book.sheet(source).map(|sheet| sheet.name.clone());
        let from = from.ok_or(BookError::UnknownSheet)?;
        let name = name.map_or_else(|| self.copy_name(&from), |name| name.trim().to_owned());
        let tables = self.table_names(source);
        let sheet = self.book.duplicate_sheet(source, &name, index, &tables)?;
        let id = sheet.id();
        let mut layout = self.layout(source).cloned();
        let mut layout = layout.take().ok_or(BookError::UnknownSheet)?;
        layout.id = id;
        layout.code_name = None;
        layout.visibility = SheetVisibility::Visible;
        let next = self.free_chart();
        let rename = StructureChange::Rename {
            sheet: id,
            from: from.clone(),
            to: name.clone(),
        };
        // Диаграммы и правила копии берут данные с неё самой.
        for (number, object) in (next..).zip(&mut layout.charts) {
            object.id = ChartId(number);
            rewrite_chart(object, (id, &from), &rename);
        }
        follow_rules(&mut layout, &from, &rename);
        for (number, own) in (self.free_picture()..).zip(&mut layout.pictures) {
            own.id = crate::PictureId(number);
        }
        for (number, own) in (self.free_figure()..).zip(&mut layout.figures) {
            own.id = crate::FigureId(number);
        }
        for look in &mut layout.tables {
            if let Some((_, name)) = tables.iter().find(|(from, _)| *from == look.name) {
                look.name.clone_from(name);
            }
        }
        crate::comment::renumber(
            &mut layout.comments,
            ro_comments::free_id(self.threads(), &self.lane.range()),
        );
        let own = |known: Option<SheetId>| known == Some(source);
        let locks = self.locks.iter().filter(|lock| own(lock.sheet));
        let barriers = self.barriers.iter().filter(|b| own(Some(b.sheet)));
        let content = SheetContent {
            locks: locks
                .map(|lock| StructureLock {
                    sheet: Some(id),
                    ..*lock
                })
                .collect(),
            barriers: barriers
                .filter_map(|barrier| {
                    let range = match barrier.range {
                        // Помеха исчезла вместе со своими ячейками.
                        Some(range) => Some(self.place_now(source, range)?),
                        None => None,
                    };
                    Some(SortBarrier {
                        sheet: id,
                        range,
                        ..barrier.clone()
                    })
                })
                .collect(),
            layout,
            linked: Linked::default(),
            change: Some(StructureChange::Copy {
                sheet: id,
                name,
                index,
                source,
                tables,
            }),
            sheet,
        };
        Ok(attach(Phrase::new("Копия листа", "Copy sheet"), content))
    }

    /// Удаляет лист. Ссылки на него становятся #REF!.
    pub fn remove_sheet(&self, sheet: SheetId) -> Result<SheetsTransaction, EditError> {
        let next = self.neighbour(sheet)?;
        let operation = Operation::DetachSheet {
            sheet,
            is_undo: false,
        };
        let label = Phrase::new("Удаление листа", "Delete sheet");
        Ok(SheetsTransaction::single(label, operation).select(top(next)))
    }

    /// Ставит лист на место `to` среди всех листов книги.
    pub fn move_sheet(&self, sheet: SheetId, to: usize) -> Result<SheetsTransaction, EditError> {
        let from = self.sheet_index(sheet).ok_or(BookError::UnknownSheet)?;
        let to = to.min(self.ends() - 1);
        let label = Phrase::new("Порядок листов", "Move sheet");
        let mut operations = Vec::new();
        if from != to {
            operations.push(Operation::MoveSheet {
                sheet,
                to,
                is_undo: false,
            });
        }
        Ok(SheetsTransaction::new(label, operations))
    }

    /// Место среди всех листов для сдвига на одну видимую вкладку.
    pub fn next_place(&self, sheet: SheetId, forward: bool) -> Option<usize> {
        let index = self.sheet_index(sheet)?;
        let visible =
            |(_, layout): &(usize, &SheetLayout)| layout.visibility == SheetVisibility::Visible;
        let mut places = self.layouts.iter().enumerate();
        let found = match forward {
            true => places.skip(index + 1).find(visible),
            false => places.by_ref().take(index).rfind(visible),
        };
        found.map(|(place, _)| place)
    }

    /// Скрывает или показывает лист.
    pub fn show_sheet(
        &self,
        sheet: SheetId,
        is_shown: bool,
    ) -> Result<SheetsTransaction, EditError> {
        let visibility = match is_shown {
            true => SheetVisibility::Visible,
            false => SheetVisibility::Hidden,
        };
        let operation = Operation::SetVisibility { sheet, visibility };
        let (label, selected) = match is_shown {
            true => (Phrase::new("Показ листа", "Show sheet"), sheet),
            false => {
                let label = Phrase::new("Скрытие листа", "Hide sheet");
                (label, self.neighbour(sheet)?)
            }
        };
        Ok(SheetsTransaction::single(label, operation).select(top(selected)))
    }

    /// Показывает все листы, которые скрыл пользователь.
    pub fn show_all_sheets(&self) -> SheetsTransaction {
        let hidden = self.hidden_sheets().map(|sheet| Operation::SetVisibility {
            sheet,
            visibility: SheetVisibility::Visible,
        });
        SheetsTransaction::new(Phrase::new("Показ листов", "Show sheets"), hidden.collect())
    }

    /// Листы, которые можно вернуть из меню. Скрытые программой сюда не входят.
    pub fn hidden_sheets(&self) -> impl Iterator<Item = SheetId> + '_ {
        let layouts = self.layouts.iter();
        layouts
            .filter(|layout| layout.visibility == SheetVisibility::Hidden)
            .map(|layout| layout.id)
    }

    /// Останется ли в книге видимый лист без этого.
    pub fn has_other_visible(&self, sheet: SheetId) -> bool {
        self.neighbour(sheet).is_ok()
    }

    pub(crate) fn apply_attach(&mut self, content: &SheetContent) -> Result<Operation, EditError> {
        if content.change.is_some() {
            self.check_list()?;
        }
        self.book.attach_sheet(&content.sheet)?;
        let index = content.sheet.index().min(self.layouts.len());
        self.layouts.insert(index, content.layout.clone());
        self.locks.extend(content.locks.iter().copied());
        self.barriers.extend(content.barriers.iter().cloned());
        match &content.change {
            Some(change) => self.structure.push(change.clone()),
            None => {
                self.structure.pop();
                self.restore_linked(&content.linked);
            }
        }
        self.publish_pivots();
        Ok(Operation::DetachSheet {
            sheet: content.sheet.id(),
            is_undo: content.change.is_some(),
        })
    }

    pub(crate) fn apply_detach(
        &mut self,
        sheet: SheetId,
        is_undo: bool,
    ) -> Result<Operation, EditError> {
        if !is_undo {
            self.check_list()?;
            self.check_lock(sheet, LockScope::Remove)?;
            // Хотя бы один видимый лист в книге остаётся всегда.
            self.neighbour(sheet)?;
        }
        let index = self.sheet_index(sheet).ok_or(BookError::UnknownSheet)?;
        let (detached, gone) = self.book.detach_sheet(sheet, !is_undo)?;
        let layout = self.layouts.remove(index);
        let mut content = SheetContent {
            sheet: detached,
            layout,
            locks: Vec::new(),
            barriers: Vec::new(),
            linked: Linked::default(),
            change: None,
        };
        self.locks.retain(|lock| {
            let stays = lock.sheet != Some(sheet);
            if !stays {
                content.locks.push(*lock);
            }
            stays
        });
        self.barriers.retain(|barrier| {
            let stays = barrier.sheet != sheet;
            if !stays {
                content.barriers.push(barrier.clone());
            }
            stays
        });
        if is_undo {
            content.change = self.structure.pop();
        } else {
            let change = StructureChange::Delete { sheet, gone };
            content.linked = self.linked();
            self.rewrite_linked(&change);
            self.structure.push(change);
        }
        self.publish_pivots();
        Ok(Operation::AttachSheet(Box::new(content)))
    }

    pub(crate) fn apply_move(
        &mut self,
        sheet: SheetId,
        to: usize,
        is_undo: bool,
    ) -> Result<Operation, EditError> {
        self.check_list()?;
        let from = self.book.move_sheet(sheet, to)?;
        let layout = self.layouts.remove(from);
        self.layouts.insert(to.min(self.layouts.len()), layout);
        if is_undo {
            self.structure.pop();
        } else {
            self.structure.push(StructureChange::Move { sheet, to });
        }
        Ok(Operation::MoveSheet {
            sheet,
            to: from,
            is_undo: !is_undo,
        })
    }

    pub(crate) fn apply_visibility(
        &mut self,
        sheet: SheetId,
        visibility: SheetVisibility,
    ) -> Result<Operation, EditError> {
        self.check_lock(sheet, LockScope::Sheets)?;
        if visibility != SheetVisibility::Visible && self.is_visible(sheet) {
            self.neighbour(sheet)?;
        }
        let layout = self.sheet_layout(sheet)?;
        Ok(Operation::SetVisibility {
            sheet,
            visibility: std::mem::replace(&mut layout.visibility, visibility),
        })
    }
}

fn attach(label: Phrase, content: SheetContent) -> SheetsTransaction {
    let sheet = content.sheet.id();
    SheetsTransaction::single(label, Operation::AttachSheet(Box::new(content))).select(top(sheet))
}

fn top(sheet: SheetId) -> Selection {
    Selection::cell(CellKey::new(sheet, Cell::default()))
}

/// Обновляет ссылки рядов диаграммы.
pub(crate) fn rewrite_chart(
    object: &mut ChartObject,
    home: (SheetId, &str),
    change: &StructureChange,
) {
    for series in &mut object.chart.series {
        let formulas = [
            &mut series.values.formula,
            &mut series.positions.formula,
            &mut series.sizes.formula,
            &mut series.categories.formula,
            &mut series.name.formula,
        ];
        for text in formulas.into_iter().flatten() {
            if let Some(updated) = rewrite_formula(text, Some(home), std::slice::from_ref(change)) {
                *text = updated;
            }
        }
    }
}

/// Формула столбца таблицы, которую скопировали вместе с листом.
pub fn rewrite_table_formula(text: &str, tables: &[(String, String)]) -> Option<String> {
    let expr = crate::references::parse(text)?;
    let updated = rename_tables(expr.clone(), tables);
    Some(crate::references::finish(text, &updated, updated != expr))
}
