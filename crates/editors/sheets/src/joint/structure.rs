//! Правка строения книги: ссылки и адреса чужих операций следуют за ней.

use ro_calc::syntax::{SheetRemoval, StructureEdit};
use ro_calc::{Cell, CellKey, Formula, FormulaKind, SheetId};
use ro_i18n::Language;
use ro_session::{Carried, Order, Places};

use super::{Edit, sheet_of};
use crate::linked::follow_layout;
use crate::structure::{Lost, move_layout};
use crate::{Content, Operation, SheetLayout, StructureChange};

/// Имя, которого у листа быть не может: ссылки без листа относятся не к
/// изменённому.
const ELSEWHERE: &str = "";

pub(super) struct Change {
    sheet: SheetId,
    /// Имя листа до правки.
    name: String,
    kind: StructureChange,
}

impl Change {
    /// Имена берутся из самой операции: у листа в документе имя могло
    /// смениться позже.
    pub fn of(step: &Edit) -> Option<Self> {
        use Operation as O;
        Some(match (&step.forward, &step.back) {
            (
                O::Restructure {
                    sheet,
                    edit,
                    undo: Some(removed),
                },
                _,
            )
            | (
                O::Restructure { sheet, edit, .. },
                O::Restructure {
                    undo: Some(removed),
                    ..
                },
            ) => {
                let name = removed.name.clone();
                Self {
                    sheet: *sheet,
                    name: name.clone(),
                    kind: StructureChange::Cells {
                        sheet: *sheet,
                        name,
                        edit: *edit,
                    },
                }
            }
            (O::RenameSheet { sheet, name, .. }, O::RenameSheet { name: from, .. }) => Self {
                sheet: *sheet,
                name: from.clone(),
                kind: StructureChange::Rename {
                    sheet: *sheet,
                    from: from.clone(),
                    to: name.clone(),
                },
            },
            (O::DetachSheet { sheet, .. }, O::AttachSheet(content)) => Self {
                sheet: *sheet,
                name: content.name().to_owned(),
                kind: StructureChange::Delete {
                    sheet: *sheet,
                    gone: SheetRemoval {
                        names: vec![content.name().to_owned()],
                        index: 0,
                        tables: content.tables(),
                    },
                },
            },
            _ => return None,
        })
    }

    fn home(&self, sheet: Option<SheetId>) -> &str {
        match sheet == Some(self.sheet) {
            true => &self.name,
            false => ELSEWHERE,
        }
    }

    fn formula(&self, formula: &Formula, sheet: SheetId) -> Formula {
        let home = self.home(Some(sheet));
        Formula::from_expr(
            self.kind.rewrite((*formula.expr).clone(), home),
            formula.kind,
        )
    }

    pub fn carry(&self, own: &Edit, order: Order) -> Option<Carried<Operation>> {
        use Operation as O;
        let edit = match &self.kind {
            StructureChange::Cells { edit, .. } => Some(*edit),
            _ => None,
        };
        let edit = edit.filter(|_| sheet_of(&own.forward) == Some(self.sheet));
        let index = |at: u32| edit.map_or(Some(at), |edit| edit.index(at));
        let cell = |own: Cell| edit.map_or(Some(own), |edit| edit.cell(own));
        let output = match &own.forward {
            O::SetCell { key, content } => {
                let Some(place) = cell(key.cell) else {
                    return Some(Carried::removed());
                };
                let content = match content {
                    Content::Value(value) => Content::Value(value.clone()),
                    Content::Formula(own) => Content::Formula(self.formula(own, key.sheet).into()),
                    Content::Stored(stored) => {
                        let formula = |own: &Formula| self.formula(own, key.sheet);
                        Content::Stored(stored.clone().moved(cell, formula))
                    }
                };
                O::SetCell {
                    key: CellKey::new(key.sheet, place),
                    content,
                }
            }
            O::SetStyle { key, style } => match cell(key.cell) {
                Some(place) => O::SetStyle {
                    key: CellKey::new(key.sheet, place),
                    style: *style,
                },
                None => return Some(Carried::removed()),
            },
            O::SetWidth {
                sheet,
                column,
                width,
            } => match edit.filter(|edit| !edit.is_rows()) {
                None => return None,
                Some(_) => O::SetWidth {
                    sheet: *sheet,
                    column: match index(*column) {
                        Some(column) => column,
                        None => return Some(Carried::removed()),
                    },
                    width: *width,
                },
            },
            O::SetHeight { sheet, row, height } => match edit.filter(|edit| edit.is_rows()) {
                None => return None,
                Some(_) => O::SetHeight {
                    sheet: *sheet,
                    row: match index(*row) {
                        Some(row) => row,
                        None => return Some(Carried::removed()),
                    },
                    height: *height,
                },
            },
            O::SetHiddenLines {
                sheet,
                line,
                hidden,
            } => {
                let is_rows = *line == crate::SheetLine::Rows;
                edit.filter(|edit| edit.is_rows() == is_rows)?;
                O::SetHiddenLines {
                    sheet: *sheet,
                    line: *line,
                    hidden: hidden.iter().filter_map(|own| index(*own)).collect(),
                }
            }
            O::SetName {
                name,
                scope,
                formula: Some(text),
            } => {
                let parsed = Formula::parse(
                    &format!("={text}"),
                    Language::English,
                    FormulaKind::Dynamic,
                    Cell::default(),
                );
                let Ok(parsed) = parsed else {
                    return Some(Carried::rejected());
                };
                let home = self.home(*scope);
                let expr = self.kind.rewrite_name((*parsed.expr).clone(), home);
                O::SetName {
                    name: name.clone(),
                    scope: *scope,
                    formula: Some(Formula::from_expr(expr, parsed.kind).source),
                }
            }
            O::Restructure {
                sheet,
                edit: mine,
                undo,
            } => {
                let theirs = edit.filter(|theirs| theirs.is_rows() == mine.is_rows())?;
                // Прежнее содержимое к сдвинутым адресам уже не подходит.
                if undo.is_some() {
                    return Some(Carried::rejected());
                }
                let parts = moved_edit(*mine, theirs, order).into_iter();
                let parts = parts.map(|edit| O::Restructure {
                    sheet: *sheet,
                    edit,
                    undo: None,
                });
                return Some(Carried::Moved(parts.collect()));
            }
            O::SortRows {
                sheet,
                range,
                order,
                undo: None,
            } => {
                let moved = edit?.range(*range);
                let is_whole = |own: &ro_calc::Range| {
                    own.end.row - own.start.row == range.end.row - range.start.row
                        && own.end.column - own.start.column
                            == range.end.column - range.start.column
                };
                match moved.filter(is_whole) {
                    Some(range) => O::SortRows {
                        sheet: *sheet,
                        range,
                        order: order.clone(),
                        undo: None,
                    },
                    None => return Some(Carried::rejected()),
                }
            }
            O::SortRows { .. } | O::Filter(_) => {
                edit?;
                return Some(Carried::rejected());
            }
            O::SetTable { table, .. } => {
                let is_plain = matches!(self.kind, StructureChange::Rename { .. })
                    || table.is_none()
                    || edit.is_none() && matches!(self.kind, StructureChange::Cells { .. });
                return (!is_plain).then(Carried::rejected);
            }
            O::RestoreCells { .. } => return Some(Carried::none()),
            // Копия сделана с прежними ссылками.
            O::AttachSheet(content) if content.has_references() => {
                return Some(Carried::rejected());
            }
            own => return self.sets(own),
        };
        Some(match output == own.forward {
            true => Carried::Same,
            false => Carried::one(output),
        })
    }

    /// Объекты листа меняются так же, как их поменяла бы правка в книге.
    fn sets(&self, own: &Operation) -> Option<Carried<Operation>> {
        let sheet = sheet_of(own)?;
        let mut layout = SheetLayout::new(sheet);
        macro_rules! sets {
            ($($kind:ident $field:ident),*) => {{
                match own {
                    $(Operation::$kind { $field, .. } => layout.$field.clone_from($field),)*
                    Operation::SetPrint { print, .. } => layout.print = (**print).clone(),
                    _ => return None,
                }
                follow_layout(&mut layout, self.home(Some(sheet)), &self.kind);
                if let StructureChange::Cells { sheet: home, edit, .. } = &self.kind
                    && *home == sheet
                {
                    move_layout(&mut layout, *edit, &mut Lost::default());
                }
                match own {
                    $(Operation::$kind { .. } => Operation::$kind {
                        sheet,
                        $field: layout.$field,
                    },)*
                    _ => Operation::SetPrint {
                        sheet,
                        print: Box::new(layout.print),
                    },
                }
            }};
        }
        let output = sets!(
            SetMerged merged,
            SetRules rules,
            SetValidations validations,
            SetLinks links,
            SetComments comments,
            SetPictures pictures,
            SetFigures figures,
            SetCharts charts,
            SetPivots pivots,
            SetSlicers slicers,
            SetScenarios scenarios,
            SetFrozen frozen
        );
        Some(match output == *own {
            true => Carried::Same,
            false => Carried::one(output),
        })
    }
}

/// Вставка или удаление строк либо столбцов после такой же чужой правки.
fn moved_edit(own: StructureEdit, over: StructureEdit, order: Order) -> Vec<StructureEdit> {
    use StructureEdit as E;
    let (at, count) = over.span();
    let (at, count) = (at as usize, count as usize);
    let places = match over.is_insertion() {
        true => Places::Added { at, count },
        false => Places::Removed { at, count },
    };
    let (at, count) = own.span();
    let (at, end) = (at as usize, (at + count) as usize);
    let index = |own: usize| u32::try_from(own).unwrap_or(u32::MAX);
    match own {
        E::InsertRows { .. } => vec![E::InsertRows {
            at: index(places.gap(at, order)),
            count,
        }],
        E::InsertColumns { .. } => vec![E::InsertColumns {
            at: index(places.gap(at, order)),
            count,
        }],
        E::DeleteRows { .. } | E::DeleteColumns { .. } => {
            let parts = places.items(at..end).into_iter();
            let parts = parts.map(|own| {
                let (at, count) = (index(own.start), index(own.len()));
                match over.is_rows() {
                    true => E::DeleteRows { at, count },
                    false => E::DeleteColumns { at, count },
                }
            });
            parts.collect()
        }
    }
}
