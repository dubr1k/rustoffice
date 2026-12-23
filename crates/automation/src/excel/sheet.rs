//! Листы книги.

use ro_basic::value::Value;
use ro_basic::{Fault, Given};
use ro_calc::{Cell, Range, SheetId};
use ro_commands::{AllowedAction, Edit};
use ro_i18n::Phrase;
use ro_macros::{ModuleKind, Project};
use ro_sheets::{Operation, SheetVisibility, SheetsTransaction, StructureChange, Workbook};

use super::Excel;
use super::thing::{Thing, Unit};
use crate::given::{arranged, given as present, needed, nothing, text, truth, whole};

const KIND: Phrase = Phrase::new(
    "макрос создаёт только обычные листы",
    "a macro can only add ordinary worksheets",
);
const SHAPES: Phrase = Phrase::new(
    "фигуры и рисунки листа макросам пока недоступны",
    "shapes and pictures of a sheet are not available to macros yet",
);
const OTHER_BOOK: Phrase = Phrase::new(
    "перенести лист в другую книгу макрос не может, укажите Before или After",
    "a macro cannot move a sheet to another workbook, set Before or After",
);
const PRINT: Phrase = Phrase::new(
    "макрос не печатает и не сохраняет файлы",
    "a macro does not print or save files",
);
const HIDE: Phrase = Phrase::new("Скрытие листа", "Hide sheet");
const MANY: Phrase = Phrase::new(
    "за один раз можно добавить не больше 255 листов",
    "no more than 255 sheets can be added at once",
);

/// Имена, под которыми Excel заводит модуль самой книги.
const BOOKS: [&str; 2] = ["thisworkbook", "этакнига"];

/// Имена модулей листов строчными буквами. Без имён в самих листах модули
/// сопоставляются по порядку.
pub(crate) fn modules(book: &Workbook, project: &Project) -> Vec<(String, SheetId)> {
    let named: Vec<(String, SheetId)> = book
        .layouts
        .iter()
        .filter_map(|own| Some((own.code_name.as_ref()?.to_lowercase(), own.id)))
        .collect();
    if !named.is_empty() {
        return named;
    }
    let own = project.modules.iter();
    let own = own.filter(|own| own.kind == ModuleKind::Document);
    let names = own.map(|own| own.name.to_lowercase());
    let names = names.filter(|name| !BOOKS.contains(&name.as_str()));
    names.zip(book.layouts.iter().map(|own| own.id)).collect()
}

impl Excel {
    /// Лист по номеру или имени.
    fn sheet_by(&self, value: &Value) -> Result<SheetId, Fault> {
        if let Some(Thing::Sheet(sheet)) = value.foreign() {
            return Ok(*sheet);
        }
        match self.plain(value)? {
            Value::Text(own) => {
                let own = self.book().book.sheet_by_name(&own);
                own.map(|own| own.id).ok_or(Fault::SUBSCRIPT)
            }
            own => {
                let layouts = &self.book().layouts;
                let at = crate::given::place(&own, layouts.len())?;
                Ok(layouts[at].id)
            }
        }
    }

    /// Место среди листов для `Before` и `After`. `None` — не указано ничего.
    fn target(&self, before: &Value, after: &Value) -> Result<Option<usize>, Fault> {
        let index = |own: &Value| {
            let sheet = self.sheet_by(own)?;
            self.book().sheet_index(sheet).ok_or(Fault::OBJECT)
        };
        match (present(before), present(after)) {
            (Some(own), _) => index(own).map(Some),
            (None, Some(own)) => Ok(Some(index(own)? + 1)),
            (None, None) => Ok(None),
        }
    }

    /// Последний добавленный лист.
    fn added(&self) -> Result<SheetId, Fault> {
        let mut changes = self.book().structure().iter().rev();
        let found = changes.find_map(|own| match own {
            StructureChange::Add { sheet, .. } | StructureChange::Copy { sheet, .. } => {
                Some(*sheet)
            }
            _ => None,
        });
        found.ok_or(Fault::OBJECT)
    }

    /// Ставит лист так, чтобы он оказался перед тем, что стоял на месте `to`.
    fn settle(&mut self, sheet: SheetId, to: usize) -> Result<(), Fault> {
        let from = self.book().sheet_index(sheet).ok_or(Fault::OBJECT)?;
        // Место считается без самого листа.
        let to = if from < to { to - 1 } else { to };
        let edit = self.book().move_sheet(sheet, to);
        self.commit(edit)
    }

    fn add_sheets(&mut self, given: &[Given]) -> Result<Value, Fault> {
        let [before, after, count, kind] = arranged(given, ["before", "after", "count", "type"])?;
        if whole(&kind)?.is_some_and(|kind| kind != -4167) {
            return Err(self.unsupported(KIND));
        }
        let count = whole(&count)?.unwrap_or(1);
        if !(1..=255).contains(&count) {
            return Err(self.unsupported(MANY));
        }
        let to = match self.target(&before, &after)? {
            Some(to) => to,
            None => self.book().sheet_index(self.active).unwrap_or(0),
        };
        for _ in 0..count {
            let edit = self.book().add_sheet(None, None);
            self.commit(edit)?;
            let sheet = self.added()?;
            self.settle(sheet, to)?;
            self.active = sheet;
        }
        Ok(Thing::Sheet(self.active).value())
    }

    pub(super) fn of_sheets(&mut self, member: &str, given: &[Given]) -> Result<Value, Fault> {
        match member {
            "count" => Ok(Value::count(self.book().layouts.len())),
            "" | "item" => {
                let [index] = arranged(given, ["index"])?;
                let sheet = self.sheet_by(needed(present(&index))?)?;
                Ok(Thing::Sheet(sheet).value())
            }
            "add" => self.add_sheets(given),
            "application" => Ok(Thing::Application.value()),
            "parent" => Ok(Thing::Book.value()),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn of_sheet(
        &mut self,
        sheet: SheetId,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        let layout = self.book().layout(sheet).ok_or(Fault::OBJECT)?;
        match member {
            "" | "name" => Ok(Value::from(self.sheet_name(sheet))),
            "codename" => {
                let own = self.modules.iter().find(|(_, own)| *own == sheet);
                let name = own.map(|(name, _)| name.as_str());
                let name = layout.code_name.as_deref().or(name);
                Ok(Value::from(name.unwrap_or_default()))
            }
            "index" => {
                let own = self.book().sheet_index(sheet).ok_or(Fault::OBJECT)?;
                Ok(Value::count(own + 1))
            }
            "type" => Ok(Value::Long(-4167)),
            "parent" => Ok(Thing::Book.value()),
            "application" => Ok(Thing::Application.value()),
            "visible" => Ok(Value::Long(match layout.visibility {
                SheetVisibility::Visible => -1,
                SheetVisibility::Hidden => 0,
                SheetVisibility::VeryHidden => 2,
            })),
            "activate" | "select" => {
                if layout.visibility != SheetVisibility::Visible {
                    return Err(Fault::host(self.language.pick(
                        "скрытый лист нельзя выбрать",
                        "a hidden sheet cannot be selected",
                    )));
                }
                self.active = sheet;
                Ok(Value::Boolean(true))
            }
            "range" => {
                let base = self.zone(sheet, Range::cell(Cell::default()));
                let zone = self.range(&base, given)?;
                Ok(Thing::Range(zone).value())
            }
            "cells" | "rows" | "columns" => {
                let unit = match member {
                    "cells" => Unit::Cells,
                    "rows" => Unit::Rows,
                    _ => Unit::Columns,
                };
                let all = self.all_cells(sheet, unit);
                Ok(Thing::Range(match given.is_empty() {
                    true => all,
                    false => self.item(&all, given)?,
                })
                .value())
            }
            "usedrange" => {
                nothing(given)?;
                Ok(Thing::Range(self.zone(sheet, self.used(sheet))).value())
            }
            "next" | "previous" => {
                let own = self.book().sheet_index(sheet).ok_or(Fault::OBJECT)?;
                let next = match member {
                    "next" => own.checked_add(1),
                    _ => own.checked_sub(1),
                };
                let next = next.and_then(|own| self.book().layouts.get(own));
                Ok(next.map_or(Value::NOTHING, |own| Thing::Sheet(own.id).value()))
            }
            "delete" => {
                nothing(given)?;
                let edit = self.book().remove_sheet(sheet);
                self.commit(edit)?;
                if self.active == sheet {
                    self.active = self.draft.selection().sheet;
                }
                self.chosen.remove(&sheet);
                Ok(Value::Boolean(true))
            }
            "copy" | "move" => self.transfer(sheet, member == "copy", given),
            "calculate" => {
                let edit = self.book().calculate(false, None);
                self.commit(Ok(edit))?;
                Ok(Value::Empty)
            }
            "evaluate" => {
                let [text] = arranged(given, ["name"])?;
                let text = self.text(needed(present(&text))?)?;
                self.evaluate(&text, sheet)
            }
            "paste" => {
                let [target, _] = arranged(given, ["destination", "link"])?;
                let target = match target.foreign::<Thing>() {
                    Some(Thing::Range(own)) => self.current(own)?,
                    _ => match self.chosen.get(&sheet) {
                        Some(own) => self.current(own)?,
                        None => self.zone(sheet, Range::cell(Cell::default())),
                    },
                };
                self.paste(&target)?;
                Ok(Value::Empty)
            }
            "protect" => self.protect(sheet, given),
            "unprotect" => {
                let [password] = arranged(given, ["password"])?;
                if layout.protection.is_some() {
                    let password = text(&password, self.locale())?;
                    self.edit(&Edit::UnprotectSheet {
                        at: self.sheet_name(sheet).to_owned(),
                        password,
                    })?;
                }
                Ok(Value::Empty)
            }
            "protectcontents" | "protectdrawingobjects" | "protectscenarios" => {
                Ok(Value::Boolean(layout.protection.is_some()))
            }
            "autofiltermode" => Ok(Value::Boolean(layout.filter.is_some())),
            "filtermode" => {
                let own = layout.filter.as_ref();
                Ok(Value::Boolean(
                    own.is_some_and(|own| !own.columns.is_empty()),
                ))
            }
            "autofilter" => Ok(match layout.filter.is_some() {
                true => Thing::Filter(sheet).value(),
                false => Value::NOTHING,
            }),
            "showalldata" => {
                self.show_all(sheet)?;
                Ok(Value::Empty)
            }
            "listobjects" => match given.is_empty() {
                true => Ok(Thing::Tables(sheet).value()),
                false => self.of_tables(sheet, "item", given),
            },
            "chartobjects" => match given.is_empty() {
                true => Ok(Thing::Charts(sheet).value()),
                false => self.of_charts(sheet, "item", given),
            },
            "comments" => match given.is_empty() {
                true => Ok(Thing::Comments(sheet).value()),
                false => self.of_comments(sheet, "item", given),
            },
            "hyperlinks" => {
                let all = self.all_cells(sheet, Unit::Cells);
                match given.is_empty() {
                    true => Ok(Thing::Links(all).value()),
                    false => self.of_links(&all, "item", given),
                }
            }
            "names" => self.of_book("names", given),
            "pagesetup" => Ok(Thing::Page(sheet).value()),
            "standardwidth" => Ok(Value::Double(super::look::letters(layout.default_width))),
            "standardheight" => Ok(Value::Double(layout.default_height)),
            "resetallpagebreaks" => {
                self.edit(&Edit::SetPrint(Box::new(ro_commands::PrintEdit {
                    at: self.sheet_name(sheet).to_owned(),
                    row_breaks: Some(String::new()),
                    column_breaks: Some(String::new()),
                    ..Default::default()
                })))?;
                Ok(Value::Empty)
            }
            "shapes" => match given.is_empty() {
                true => Ok(Thing::Shapes(sheet).value()),
                false => self.of_shapes(sheet, "item", given),
            },
            "pictures" | "drawingobjects" | "oleobjects" | "buttons" => {
                Err(self.unsupported(SHAPES))
            }
            "printout" | "printpreview" | "exportasfixedformat" | "saveas" => {
                Err(self.unsupported(PRINT))
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn set_sheet(
        &mut self,
        sheet: SheetId,
        member: &str,
        value: Value,
    ) -> Result<(), Fault> {
        match member {
            "name" => {
                let name = self.text(&value)?;
                self.edit(&Edit::RenameSheet {
                    at: self.sheet_name(sheet).to_owned(),
                    name,
                })
            }
            "visible" => {
                // True и False — те же числа -1 и 0.
                let own = match self.plain(&value)? {
                    Value::Boolean(own) => -i64::from(own),
                    own => own.whole()?,
                };
                let known = self.book().layout(sheet).ok_or(Fault::OBJECT)?.visibility;
                let target = match own {
                    -1 | 1 => SheetVisibility::Visible,
                    0 => SheetVisibility::Hidden,
                    2 => SheetVisibility::VeryHidden,
                    _ => return Err(Fault::ARGUMENT),
                };
                if known == target {
                    return Ok(());
                }
                let is_shown = target == SheetVisibility::Visible;
                if is_shown || known == SheetVisibility::Visible {
                    let edit = self.book().show_sheet(sheet, is_shown);
                    self.commit(edit)?;
                }
                if !is_shown {
                    let visibility = target;
                    let operation = Operation::SetVisibility { sheet, visibility };
                    let edit = SheetsTransaction::single(HIDE, operation);
                    self.commit(Ok(edit))?;
                    if self.active == sheet {
                        self.active = self.book().first_sheet().unwrap_or(sheet);
                    }
                }
                Ok(())
            }
            "autofiltermode" => {
                let known = self.book().layout(sheet).and_then(|own| own.filter.clone());
                match (self.truth(&value)?, known) {
                    (false, Some(own)) => {
                        let edit = self.book().clear_filter(sheet, own.range);
                        self.commit(edit)
                    }
                    (false, None) => Ok(()),
                    // Включить отбор можно только на диапазоне, так же в Excel.
                    (true, _) => Err(Fault::ARGUMENT.about(member)),
                }
            }
            "enablecalculation" | "enableselection" | "displaypagebreaks" | "scrollarea" => Ok(()),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    /// Область с данными. У пустого листа это A1.
    pub(super) fn used(&self, sheet: SheetId) -> Range {
        let data = self.book().book.sheet(sheet);
        let mut own: Option<Range> = None;
        for (cell, value) in data.into_iter().flat_map(|own| own.values()) {
            let key = ro_calc::CellKey::new(sheet, cell);
            if value.is_blank() && self.book().book.formula(key).is_none() {
                continue;
            }
            let range = own.get_or_insert(Range::cell(cell));
            range.start.row = range.start.row.min(cell.row);
            range.start.column = range.start.column.min(cell.column);
            range.end.row = range.end.row.max(cell.row);
            range.end.column = range.end.column.max(cell.column);
        }
        own.unwrap_or(Range::cell(Cell::default()))
    }

    fn transfer(&mut self, sheet: SheetId, is_copy: bool, given: &[Given]) -> Result<Value, Fault> {
        let [before, after] = arranged(given, ["before", "after"])?;
        let to = self.target(&before, &after)?;
        let to = to.ok_or_else(|| self.unsupported(OTHER_BOOK))?;
        let own = match is_copy {
            true => {
                let from = self.book().sheet_index(sheet).ok_or(Fault::OBJECT)?;
                let edit = self.book().copy_sheet(sheet, None);
                self.commit(edit)?;
                let own = self.added()?;
                // Копия встала сразу за источником и сдвинула листы правее.
                self.settle(own, if to > from { to + 1 } else { to })?;
                own
            }
            false => {
                self.settle(sheet, to)?;
                sheet
            }
        };
        self.active = own;
        Ok(Value::Boolean(true))
    }

    fn protect(&mut self, sheet: SheetId, given: &[Given]) -> Result<Value, Fault> {
        const NAMES: [&str; 16] = [
            "password",
            "drawingobjects",
            "contents",
            "scenarios",
            "userinterfaceonly",
            "allowformattingcells",
            "allowformattingcolumns",
            "allowformattingrows",
            "allowinsertingcolumns",
            "allowinsertingrows",
            "allowinsertinghyperlinks",
            "allowdeletingcolumns",
            "allowdeletingrows",
            "allowsorting",
            "allowfiltering",
            "allowusingpivottables",
        ];
        const RIGHTS: [AllowedAction; 11] = [
            AllowedAction::FormatCells,
            AllowedAction::FormatColumns,
            AllowedAction::FormatRows,
            AllowedAction::InsertColumns,
            AllowedAction::InsertRows,
            AllowedAction::InsertLinks,
            AllowedAction::DeleteColumns,
            AllowedAction::DeleteRows,
            AllowedAction::Sort,
            AllowedAction::Filter,
            AllowedAction::Pivots,
        ];
        let own = arranged(given, NAMES)?;
        let locale = self.locale();
        let mut allow = vec![AllowedAction::SelectLocked, AllowedAction::SelectUnlocked];
        // Без `DrawingObjects:=True` фигуры остаются доступными.
        if !truth(&own[1], locale)?.unwrap_or(true) {
            allow.push(AllowedAction::Objects);
        }
        if !truth(&own[3], locale)?.unwrap_or(true) {
            allow.push(AllowedAction::Scenarios);
        }
        for (value, right) in own[5..].iter().zip(RIGHTS) {
            if truth(value, locale)?.unwrap_or(false) {
                allow.push(right);
            }
        }
        self.edit(&Edit::ProtectSheet {
            at: self.sheet_name(sheet).to_owned(),
            allow: Some(allow),
            password: text(&own[0], locale)?,
        })?;
        Ok(Value::Empty)
    }
}
