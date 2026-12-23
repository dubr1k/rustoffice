//! Действия в книге: адреса прямые, поэтому макрос не зависит от выделения.

mod areas;
mod cells;
mod lines;
mod look;

use std::collections::{BTreeMap, BTreeSet};

use ro_calc::syntax::StructureEdit;
use ro_calc::{Cell, MAX_COLUMNS, MAX_ROWS, Range, SheetId};
use ro_session::{Played, Tape};
use ro_sheets::{Operation, Selection, SheetVisibility, StructureChange, Workbook};

use super::script::{Script, literal};
use crate::excel::short;

type Step<'a> = Played<'a, Workbook>;
type Touched = BTreeMap<SheetId, BTreeSet<Cell>>;

/// Пишет код и помнит, какой лист в макросе активен.
struct Scribe {
    script: Script,
    /// `None` — после удаления листа это решает программа.
    sheet: Option<SheetId>,
}

/// `None` — историю не удалось отмотать к началу.
pub(super) fn record(mut tape: Tape<Workbook>, start: Selection) -> Option<Script> {
    let mut scribe = Scribe {
        script: Script::default(),
        sheet: Some(start.sheet),
    };
    if !tape.rewind() {
        return None;
    }
    while let Some(step) = tape.play() {
        scribe.step(&step);
    }
    Some(scribe.script)
}

fn name_of(book: &Workbook, sheet: SheetId) -> String {
    let own = book.book.sheet(sheet);
    own.map(|own| literal(&own.name)).unwrap_or_default()
}

/// Первая ячейка пустой книги считается от нуля, а код — от единицы.
fn rows(first: u32, last: u32) -> Range {
    Range::new(Cell::new(first, 0), Cell::new(last, MAX_COLUMNS - 1))
}

fn columns(first: u32, last: u32) -> Range {
    Range::new(Cell::new(0, first), Cell::new(MAX_ROWS - 1, last))
}

/// `Rows("3:5")` или `Columns("B:C")`.
fn whole(range: Range) -> String {
    let own = if range.rows() == MAX_ROWS {
        "Columns"
    } else {
        "Rows"
    };
    format!("{own}({})", literal(&short(range)))
}

fn span(range: Range) -> String {
    format!("Range({})", literal(&short(range)))
}

impl Scribe {
    /// Делает лист активным. `book` — книга, в которой у него нынешнее имя.
    fn go(&mut self, book: &Workbook, sheet: SheetId) {
        if self.sheet != Some(sheet) {
            self.script
                .code(format!("Sheets({}).Select", name_of(book, sheet)));
            self.sheet = Some(sheet);
        }
    }

    fn step(&mut self, step: &Step<'_>) {
        let (size, sheet) = (self.script.size(), self.sheet);
        let own = step.operations;
        let is_shift = |own: &Operation| {
            matches!(
                own,
                Operation::Restructure { .. } | Operation::SortRows { .. }
            )
        };
        // Строки и столбцы с собой переносят всё, что на них стоит: макрос
        // повторит это сам.
        let is_done = match own.iter().any(is_shift) {
            true => self.shift(step),
            false => self.plain(step),
        };
        if !is_done {
            // Строк шага в макросе нет, значит активен прежний лист.
            self.script.settle(size, step.label);
            self.sheet = sheet;
        }
    }

    /// Вставка, удаление и сортировка строк и столбцов.
    fn shift(&mut self, step: &Step<'_>) -> bool {
        let mut is_done = true;
        for operation in step.operations {
            match operation {
                Operation::Restructure { sheet, edit, .. } => {
                    self.go(&step.was, *sheet);
                    let (range, member) = match *edit {
                        StructureEdit::InsertRows { at, count } => {
                            (rows(at, at + count - 1), "Insert")
                        }
                        StructureEdit::DeleteRows { at, count } => {
                            (rows(at, at + count - 1), "Delete")
                        }
                        StructureEdit::InsertColumns { at, count } => {
                            (columns(at, at + count - 1), "Insert")
                        }
                        StructureEdit::DeleteColumns { at, count } => {
                            (columns(at, at + count - 1), "Delete")
                        }
                    };
                    self.script.code(format!("{}.{member}", whole(range)));
                }
                Operation::SortRows {
                    sheet,
                    range,
                    order,
                    ..
                } => is_done &= self.sort(step, *sheet, *range, order),
                Operation::SetCell { .. } | Operation::Filter(_) => is_done = false,
                _ => {}
            }
        }
        is_done
    }

    fn plain(&mut self, step: &Step<'_>) -> bool {
        let (mut values, mut styles) = (Touched::new(), Touched::new());
        let mut sheets: BTreeSet<SheetId> = BTreeSet::new();
        let mut is_done = true;
        for operation in step.operations {
            match operation {
                Operation::SetCell { key, .. } => {
                    values.entry(key.sheet).or_default().insert(key.cell);
                }
                Operation::SetStyle { key, .. } => {
                    styles.entry(key.sheet).or_default().insert(key.cell);
                }
                Operation::AddFormat { .. }
                | Operation::DropFormat { .. }
                | Operation::SetMacros(_) => {}
                Operation::SetWidth { sheet, .. }
                | Operation::SetHeight { sheet, .. }
                | Operation::SetHiddenLines { sheet, .. }
                | Operation::SetMerged { sheet, .. }
                | Operation::SetFrozen { sheet, .. } => {
                    sheets.insert(*sheet);
                }
                Operation::Filter(_) => sheets.extend(step.now.layouts.iter().map(|own| own.id)),
                Operation::Calculate { .. } => self.script.code("Calculate"),
                Operation::SetName {
                    name,
                    scope: None,
                    formula,
                } => {
                    let name = literal(name);
                    self.script.code(match formula {
                        Some(own) => format!(
                            "ActiveWorkbook.Names.Add Name:={name}, RefersTo:={}",
                            literal(&format!("={own}"))
                        ),
                        None => format!("ActiveWorkbook.Names({name}).Delete"),
                    });
                }
                Operation::RenameSheet { sheet, name, .. } => self.script.code(format!(
                    "Sheets({}).Name = {}",
                    name_of(&step.was, *sheet),
                    literal(name)
                )),
                Operation::AttachSheet(_) => is_done &= self.attach(step),
                Operation::DetachSheet { sheet, .. } => {
                    self.script
                        .code(format!("Sheets({}).Delete", name_of(&step.was, *sheet)));
                    self.sheet = None;
                }
                Operation::MoveSheet { sheet, .. } => self.reorder(step.now, *sheet),
                Operation::SetVisibility { sheet, visibility } => {
                    let state = match visibility {
                        SheetVisibility::Visible => "xlSheetVisible",
                        SheetVisibility::Hidden => "xlSheetHidden",
                        SheetVisibility::VeryHidden => "xlSheetVeryHidden",
                    };
                    let name = name_of(step.now, *sheet);
                    self.script
                        .code(format!("Sheets({name}).Visible = {state}"));
                    if state != "xlSheetVisible" && self.sheet == Some(*sheet) {
                        self.sheet = None;
                    }
                }
                _ => is_done = false,
            }
        }
        // Удалённый лист менять уже нечем.
        sheets.retain(|own| step.now.layout(*own).is_some());
        for sheet in &sheets {
            self.unmerge(step, *sheet);
        }
        for (sheet, cells) in &values {
            is_done &= self.contents(step, *sheet, cells);
        }
        for (sheet, cells) in &styles {
            is_done &= self.look(step, *sheet, cells);
        }
        for sheet in sheets {
            self.merge(step, sheet);
            self.sizes(step, sheet);
            self.hidden(step, sheet);
            self.frozen(step, sheet);
            is_done &= self.filter(step, sheet);
        }
        is_done
    }

    /// Новый лист или копия.
    fn attach(&mut self, step: &Step<'_>) -> bool {
        let known = |sheet: SheetId| step.was.layout(sheet).is_some();
        let mut all = step.now.layouts.iter().map(|own| own.id);
        let Some(new) = all.find(|own| !known(*own)) else {
            return false;
        };
        let mut changes = step.now.structure().iter().rev();
        let member = changes.find_map(|own| match own {
            StructureChange::Add { sheet, .. } if *sheet == new => Some("Sheets.Add".to_owned()),
            StructureChange::Copy { sheet, source, .. } if *sheet == new => {
                Some(format!("Sheets({}).Copy", name_of(&step.was, *source)))
            }
            _ => None,
        });
        let (Some(member), Some(place)) = (member, place(step.now, new)) else {
            return false;
        };
        self.script.code(format!("{member} {place}"));
        self.sheet = Some(new);
        true
    }

    fn reorder(&mut self, book: &Workbook, sheet: SheetId) {
        if let Some(place) = place(book, sheet) {
            let name = name_of(book, sheet);
            self.script.code(format!("Sheets({name}).Move {place}"));
            self.sheet = Some(sheet);
        }
    }
}

/// Место листа рядом с соседом. `None` — лист в книге один.
fn place(book: &Workbook, sheet: SheetId) -> Option<String> {
    let at = book.sheet_index(sheet)?;
    let near = |at: usize| book.layouts.get(at).map(|own| name_of(book, own.id));
    match at.checked_sub(1).and_then(near) {
        Some(own) => Some(format!("After:=Sheets({own})")),
        None => near(at + 1).map(|own| format!("Before:=Sheets({own})")),
    }
}
