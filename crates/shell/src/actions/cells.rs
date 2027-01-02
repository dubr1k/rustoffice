//! Оформление и объединение ячеек книги.

use ro_calc::{Cell, CellKey};
use ro_sheets::{
    BorderSides, CellBorder, ColumnFilter, ConditionalRule, EditError, PivotPlace, PivotSpec,
    SheetsSession, SheetsTransaction, Validation, VerticalAlign,
};

#[derive(Debug, Clone, PartialEq)]
pub enum CellAction {
    /// Имя шрифта.
    Font(String),
    Vertical(VerticalAlign),
    /// Сдвигает текст от края на шаг дальше или ближе.
    Indent {
        more: bool,
    },
    /// Включает или выключает перенос текста.
    Wrap,
    /// `line` равен `None`, если линии убирают.
    Borders {
        sides: BorderSides,
        line: Option<CellBorder>,
    },
    /// Объединяет выделение. `discard` разрешает удалить данные всех ячеек,
    /// кроме первой.
    Merge {
        discard: bool,
    },
    Split,
    /// Ставит гиперссылку на выделение.
    Link {
        target: String,
        tip: String,
    },
    /// Примечания листа.
    Comment(ro_sheets::CommentEdit),
    /// Рисунок листа.
    Picture(ro_sheets::PictureId, ro_sheets::PictureEdit),
    /// Правка фигуры листа.
    Figure(ro_sheets::FigureId, ro_sheets::FigureEdit),
    /// Правка диаграммы листа.
    Chart(ro_sheets::ChartId, ro_sheets::ChartEdit),
    /// Делает из выделения таблицу Excel.
    AddTable,
    /// Правка таблицы с этим именем.
    Table(String, ro_sheets::TableEdit),
    /// Строит сводную по выделению на новом листе.
    AddPivot,
    /// Срез по полю сводной с этим номером.
    AddSlicer(ro_sheets::PivotId, usize),
    Slicer(ro_sheets::SlicerId, ro_sheets::SlicerEdit),
    Pivot(ro_sheets::PivotId, ro_sheets::PivotEdit),
    RemovePivot(ro_sheets::PivotId),
    /// Перечитывает источники всех сводных книги.
    RefreshPivots,
    Protection(super::ProtectionAction),
    Scenario(ScenarioAction),
    /// Условное форматирование.
    Rules(RuleAction),
    /// Проверка данных.
    Validation(ValidationAction),
    /// Параметры печати листа.
    Print(Box<ro_sheets::PrintSetup>),
    /// Условие отбора для столбца этой ячейки. `None` убирает его.
    Filter {
        cell: Cell,
        own: Option<Box<ColumnFilter>>,
    },
}

/// Действие со сценарием листа.
#[derive(Debug, Clone, PartialEq)]
pub enum ScenarioAction {
    /// Сохраняет значения выделенных ячеек.
    Set {
        name: String,
        comment: String,
    },
    Show(String),
    Remove(String),
}

/// Правка проверки данных листа. Номера считаются с нуля.
#[derive(Debug, Clone, PartialEq)]
pub enum ValidationAction {
    /// Ставит правило на его области вместо прежних.
    Set(Box<Validation>),
    Replace(usize, Box<Validation>),
    Remove(usize),
    /// Снимает проверку с выделения.
    Clear,
}

/// Правка правил листа. Номера считаются с нуля, старшее правило первое.
#[derive(Debug, Clone, PartialEq)]
pub enum RuleAction {
    Add(Box<ConditionalRule>),
    Replace(usize, Box<ConditionalRule>),
    Remove(usize),
    Move {
        index: usize,
        to: usize,
    },
    /// Снимает правила с выделения.
    Clear,
}

impl From<CellAction> for super::Action {
    fn from(action: CellAction) -> Self {
        Self::Cells(action)
    }
}

pub(super) fn transaction(
    session: &SheetsSession,
    action: &CellAction,
) -> Result<SheetsTransaction, EditError> {
    let (book, selection) = (session.model(), session.selection());
    match action {
        CellAction::Font(name) => book.restyle(selection, |format| format.font.clone_from(name)),
        CellAction::Vertical(align) => book.restyle(selection, |format| format.vertical = *align),
        CellAction::Indent { more } => {
            let step = if *more { 1 } else { -1 };
            book.restyle(selection, |format| {
                let indent = format.shown_indent().saturating_add_signed(step);
                format.set_indent(indent);
            })
        }
        CellAction::Wrap => {
            let wrap = !book.format(selection.key()).wrap;
            book.restyle(selection, |format| format.wrap = wrap)
        }
        CellAction::Borders { sides, line } => book.set_borders(selection, *sides, *line),
        CellAction::Merge { discard } => book.merge(selection, *discard),
        CellAction::Split => book.unmerge(selection),
        CellAction::Link { target, tip } => book.set_link(selection, target, tip),
        CellAction::Comment(edit) => book.edit_comments(selection, edit),
        CellAction::Picture(id, edit) => book.edit_picture(*id, edit),
        CellAction::Figure(id, edit) => book.edit_figure(*id, edit),
        CellAction::Chart(id, edit) => book.edit_chart(*id, edit),
        CellAction::AddTable => book.add_table(selection, None, None, None),
        CellAction::Table(name, edit) => book.edit_table(name, edit),
        CellAction::AddPivot => {
            let source = book.pivot_source_at(selection.sheet, selection.range());
            book.add_pivot(source, PivotPlace::NewSheet, &PivotSpec::default())
        }
        CellAction::Pivot(id, edit) => book.edit_pivot(*id, std::slice::from_ref(edit)),
        CellAction::RemovePivot(id) => book.remove_pivot(*id),
        CellAction::AddSlicer(id, field) => book.add_slicer(*id, *field, None),
        CellAction::Slicer(id, edit) => book.edit_slicer(*id, edit),
        CellAction::RefreshPivots => book.refresh_pivots().map(|(edit, _)| edit),
        CellAction::Protection(action) => super::sheet_protection::transaction(session, action),
        CellAction::Scenario(action) => {
            let sheet = selection.sheet;
            match action {
                ScenarioAction::Set { name, comment } => {
                    let comment = Some(comment.as_str()).filter(|text| !text.is_empty());
                    book.set_scenario((sheet, selection.range()), name, None, comment)
                }
                ScenarioAction::Show(name) => book.show_scenario(sheet, name),
                ScenarioAction::Remove(name) => book.remove_scenario(sheet, name),
            }
        }
        CellAction::Print(setup) => book.set_print(selection.sheet, (**setup).clone()),
        CellAction::Filter { cell, own } => {
            let key = CellKey::new(selection.sheet, *cell);
            book.filter_column(key, own.as_deref().cloned())
        }
        CellAction::Validation(action) => {
            let sheet = selection.sheet;
            match action {
                ValidationAction::Set(own) => book.set_validation(sheet, (**own).clone()),
                ValidationAction::Replace(index, own) => {
                    book.replace_validation(sheet, *index, (**own).clone())
                }
                ValidationAction::Remove(index) => book.remove_validation(sheet, *index),
                ValidationAction::Clear => book.clear_validations(sheet, selection.range()),
            }
        }
        CellAction::Rules(action) => {
            let sheet = selection.sheet;
            match action {
                RuleAction::Add(rule) => book.add_rule(sheet, (**rule).clone(), 0),
                RuleAction::Replace(index, rule) => {
                    book.replace_rule(sheet, *index, (**rule).clone())
                }
                RuleAction::Remove(index) => book.remove_rule(sheet, *index),
                RuleAction::Move { index, to } => book.move_rule(sheet, *index, *to),
                RuleAction::Clear => book.clear_rules(sheet, selection.range()),
            }
        }
    }
}

pub(super) fn is_available(session: &SheetsSession, action: &CellAction) -> bool {
    let (book, selection) = (session.model(), session.selection());
    let range = selection.range();
    match action {
        CellAction::Merge { .. } => {
            let layout = book.layout(selection.sheet);
            !range.is_single() && layout.is_some_and(|layout| !layout.merged.contains(&range))
        }
        CellAction::Split => book.has_merged(selection.sheet, range),
        CellAction::AddTable => book.table_at(selection.key()).is_none(),
        CellAction::AddPivot => book.pivot_at(selection.key()).is_none(),
        CellAction::RefreshPivots => book.pivots().any(|(_, own)| own.lock.is_none()),
        _ => true,
    }
}
