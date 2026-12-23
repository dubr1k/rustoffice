//! Действия в ячейках XLSX.

use ro_calc::syntax::StructureEdit;
use ro_calc::{Cell, CellKey, MAX_COLUMNS, MAX_ROWS, Range, column_name};
use ro_commands::{Edit, plan};
use ro_documents::{OpenDocument, spreadsheet_now};
use ro_i18n::{Language, Localize, Phrase, tr};
use ro_sheets::{
    CellFormat, EditError, HorizontalAlign, NumberFormat, Selection, SheetsSession,
    SheetsTransaction, SortKey,
};
use serde_json::Value as Json;

use super::{Action, Align, ChartAction, FigureAction, Line, TextState, unsuitable};

/// Действия с листом целиком.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SheetAction {
    /// Новый лист после текущего.
    Add,
    Copy,
    Remove,
    /// Сдвигает лист на одну вкладку вперёд или назад.
    Shift {
        forward: bool,
    },
    Hide,
    /// Показывает все скрытые листы.
    ShowAll,
}

fn sheet_action(
    session: &SheetsSession,
    action: SheetAction,
) -> Result<SheetsTransaction, EditError> {
    let (book, sheet) = (session.model(), session.selection().sheet);
    match action {
        SheetAction::Add => book.add_sheet(None, Some(sheet)),
        SheetAction::Copy => book.copy_sheet(sheet, None),
        SheetAction::Remove => book.remove_sheet(sheet),
        SheetAction::Shift { forward } => {
            let to = book.next_place(sheet, forward);
            book.move_sheet(sheet, to.or(book.sheet_index(sheet)).unwrap_or_default())
        }
        SheetAction::Hide => book.show_sheet(sheet, false),
        SheetAction::ShowAll => Ok(book.show_all_sheets()),
    }
}

fn is_sheet_action_available(session: &SheetsSession, action: SheetAction) -> bool {
    let (book, sheet) = (session.model(), session.selection().sheet);
    match action {
        SheetAction::Add | SheetAction::Copy => true,
        SheetAction::Remove | SheetAction::Hide => book.has_other_visible(sheet),
        SheetAction::Shift { forward } => book.next_place(sheet, forward).is_some(),
        SheetAction::ShowAll => book.hidden_sheets().next().is_some(),
    }
}

/// Кегль текста новой фигуры: обычный размер текста Excel.
const FIGURE_TEXT: u32 = 1100;

pub(super) fn run(
    session: &mut SheetsSession,
    action: &Action,
    language: Language,
    gesture: Option<ro_session::MergeKey>,
) -> Result<(), String> {
    let selection = *session.selection();
    let current = state(session);
    let transaction = {
        let book = session.model();
        let restyle = |change: &dyn Fn(&mut CellFormat)| book.restyle(&selection, change);
        match action {
            Action::SelectAll => {
                let sheet = book.book.sheet(selection.sheet);
                let last = sheet.map(|sheet| sheet.extent()).unwrap_or_default();
                session.select(Selection {
                    active: Cell::default(),
                    anchor: last,
                    ..selection
                });
                return Ok(());
            }
            Action::Sheet(action) => sheet_action(session, *action),
            Action::Cells(action) => super::cells::transaction(session, action),
            Action::Lines(action) => super::lines::transaction(session, *action),
            Action::Chart(ChartAction::Add(kind)) => {
                let change = ro_sheets::charts::ChartChange {
                    kind: Some(*kind),
                    ..Default::default()
                };
                let source = (selection.sheet, selection.range());
                book.insert_chart(source, None, &change, None)
            }
            Action::Figure(action) => {
                let Some(figure) = action.art(FIGURE_TEXT) else {
                    return Err(unsuitable(language));
                };
                book.insert_figure(selection.key(), figure, None)
            }
            Action::Delete => book.clear(&selection),
            Action::Link(Some(target)) => {
                let known = book.link_at(selection.key());
                let tip = known.map_or("", |link| link.tip.as_str());
                book.set_link(&selection, target, tip)
            }
            Action::Link(None) => book.remove_link(&selection),
            Action::Fill => book.fill(&selection),
            Action::Series(kind) => book.series(&selection, *kind),
            Action::Insert(line) => {
                let (at, count) = span(&selection, *line);
                let edit = match line {
                    Line::Rows => StructureEdit::InsertRows { at, count },
                    Line::Columns => StructureEdit::InsertColumns { at, count },
                };
                book.edit_structure(selection.sheet, edit)
            }
            Action::Remove(line) => {
                let (at, count) = span(&selection, *line);
                let edit = match line {
                    Line::Rows => StructureEdit::DeleteRows { at, count },
                    Line::Columns => StructureEdit::DeleteColumns { at, count },
                };
                book.edit_structure(selection.sheet, edit)
            }
            Action::Sort { descending } => {
                let key = SortKey {
                    column: selection.active.column,
                    descending: *descending,
                };
                book.sort_area(&selection)
                    .and_then(|area| match area.body() {
                        Some(body) if body.rows() > 1 => book.sort(selection.sheet, area, &[key]),
                        _ => Err(EditError::NothingToSort),
                    })
            }
            Action::FilterByMonth => {
                book.filter_grouped_samples(&selection, Some(ro_sheets::DateGroup::Month))
            }
            Action::FilterByQuarter => book.filter_quarters(&selection),
            Action::FilterByYear => {
                book.filter_grouped_samples(&selection, Some(ro_sheets::DateGroup::Year))
            }
            Action::FilterBySelection => book.filter_samples(&selection),
            Action::FilterByCell => book.filter_selection(&selection),
            Action::ClearFilter => {
                let Some(filter) = book
                    .layout(selection.sheet)
                    .and_then(|layout| layout.filter.as_ref())
                else {
                    return Err(unsuitable(language));
                };
                book.clear_filter(selection.sheet, filter.range)
            }
            Action::Recalculate => {
                let now = spreadsheet_now(ro_host::utc_offset_minutes());
                Ok(book.calculate(true, Some(now)))
            }
            Action::Bold => restyle(&|format| format.bold = !current.bold),
            Action::Italic => restyle(&|format| format.italic = !current.italic),
            Action::Underline => restyle(&|format| format.underline = !current.underline),
            Action::Strike => restyle(&|format| format.strike = !current.strike),
            Action::Size(points) => restyle(&|format| format.size = points.clamp(1.0, 409.0)),
            Action::Color(color) => restyle(&|format| format.color = Some(*color)),
            Action::Background(color) => restyle(&|format| format.fill = *color),
            Action::NumberFormat(code) => {
                restyle(&|format| format.number = NumberFormat::new(code))
            }
            Action::Align(align) => {
                let align = match align {
                    Align::Start => HorizontalAlign::Left,
                    Align::Center => HorizontalAlign::Center,
                    Align::End => HorizontalAlign::Right,
                    Align::Justify => return Err(unsuitable(language)),
                };
                restyle(&|format| format.horizontal = align)
            }
            _ => return Err(unsuitable(language)),
        }
    };
    let transaction = transaction.map_err(|error: EditError| error.localize(language))?;
    let result = super::commit_step(session, transaction, gesture);
    result.map_err(|error| error.localize(language))
}

/// Первая выделенная строка или столбец и их число.
fn span(selection: &Selection, line: Line) -> (u32, u32) {
    let range = selection.range();
    match line {
        Line::Rows => (range.start.row, range.rows()),
        Line::Columns => (range.start.column, range.columns()),
    }
}

pub(super) fn is_available(session: &SheetsSession, action: &Action) -> bool {
    if let Action::Sheet(action) = action {
        return is_sheet_action_available(session, *action);
    }
    if let Action::Cells(action) = action {
        return super::cells::is_available(session, action);
    }
    if let Action::Lines(action) = action {
        return super::lines::is_available(session, *action);
    }
    if matches!(action, Action::ClearFilter) {
        return session
            .model()
            .layout(session.selection().sheet)
            .is_some_and(|layout| layout.filter.is_some());
    }
    if matches!(action, Action::Link(None)) {
        return session.model().link_at(session.selection().key()).is_some();
    }
    if let Action::Series(_) = action {
        return session.model().sample(session.selection()).is_some();
    }
    if let Action::Insert(line) | Action::Remove(line) = action {
        // Выделенный целиком столбец содержит все строки листа: действие
        // относится к столбцам.
        let limit = match line {
            Line::Rows => MAX_ROWS,
            Line::Columns => MAX_COLUMNS,
        };
        return span(session.selection(), *line).1 < limit;
    }
    matches!(
        action,
        Action::SelectAll
            | Action::Delete
            | Action::Fill
            | Action::Sort { .. }
            | Action::FilterByCell
            | Action::FilterBySelection
            | Action::FilterByMonth
            | Action::FilterByQuarter
            | Action::FilterByYear
            | Action::Recalculate
            | Action::Chart(ChartAction::Add(_))
            | Action::Figure(
                FigureAction::Shape(_)
                    | FigureAction::Arrow
                    | FigureAction::TextBox
                    | FigureAction::Diagram(_)
            )
            | Action::Bold
            | Action::Italic
            | Action::Underline
            | Action::Strike
            | Action::Size(_)
            | Action::Color(_)
            | Action::Background(_)
            | Action::NumberFormat(_)
            | Action::Align(Align::Start | Align::Center | Align::End)
    )
}

pub(super) fn sort_summary(
    session: &SheetsSession,
    descending: bool,
    language: Language,
) -> Option<String> {
    let (book, selection) = (session.model(), session.selection());
    let area = book.sort_area(selection).ok()?;
    let start = book.address(CellKey::new(selection.sheet, area.body()?.start));
    let end = area.range.end;
    let column = column_name(selection.active.column);
    let direction = match descending {
        true => language.pick("по убыванию", "descending"),
        false => language.pick("по возрастанию", "ascending"),
    };
    let header = match area.has_header {
        true => language.pick(", заголовок на месте", ", header kept"),
        false => "",
    };
    Some(tr!(
        language,
        "Отсортировано {start}:{end} по столбцу {column} {direction}{header}.",
        "Sorted {start}:{end} by column {column}, {direction}{header}."
    ))
}

pub(super) fn state(session: &SheetsSession) -> TextState {
    let format = session.model().format(session.selection().key());
    TextState {
        bold: format.bold,
        italic: format.italic,
        underline: format.underline,
        strike: format.strike,
        size: Some(format.size),
        color: format.color,
        font: Some(format.font.clone()),
        align: match format.horizontal {
            HorizontalAlign::Left => Some(Align::Start),
            HorizontalAlign::Center => Some(Align::Center),
            HorizontalAlign::Right => Some(Align::End),
            _ => None,
        },
        ..TextState::default()
    }
}

/// Показанные значения: табуляция между столбцами, перевод строки между
/// строками. Такой текст понимают Excel и другие таблицы.
pub(super) fn copy(session: &SheetsSession, language: Language) -> String {
    let (book, selection) = (session.model(), session.selection());
    let range = selection.range();
    let extent = book.book.sheet(selection.sheet).map(|sheet| sheet.extent());
    let extent = extent.unwrap_or_default();
    let last = Cell::new(
        range.end.row.min(extent.row.max(range.start.row)),
        range.end.column.min(extent.column.max(range.start.column)),
    );
    let range = Range::new(range.start, last);
    let rows = (range.start.row..=range.end.row).map(|row| {
        let columns = range.start.column..=range.end.column;
        let cells = columns.map(|column| {
            let key = CellKey::new(selection.sheet, Cell::new(row, column));
            quote(&book.shown(key, language).text)
        });
        cells.collect::<Vec<_>>().join("\t")
    });
    rows.collect::<Vec<_>>().join("\n")
}

fn quote(text: &str) -> String {
    if text.contains(['\t', '\n', '"']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.to_owned()
    }
}

pub(super) fn paste(
    document: &mut OpenDocument,
    text: &str,
    language: Language,
) -> Result<(), String> {
    const LABEL: Phrase = Phrase::new("Вставка", "Paste");
    let OpenDocument::Sheets(opened) = &*document else {
        return Err(unsuitable(language));
    };
    let start = opened.session.selection().range().start;
    let key = CellKey::new(opened.session.selection().sheet, start);
    let rows = split(text).into_iter();
    let values = rows.map(|row| row.into_iter().map(Json::from).collect());
    let edit = Edit::SetCells {
        at: opened.session.model().address(key),
        values: values.collect(),
        interpret: true,
    };
    let plan = plan(document, &[edit], LABEL, language);
    let plan = plan.map_err(|error| error.localize(language))?;
    plan.apply(document)
        .map_err(|error| error.localize(language))
}

/// Разбирает текст из буфера обмена. Кавычки защищают переводы строк внутри
/// ячейки, как их записывает Excel.
fn split(text: &str) -> Vec<Vec<String>> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let text = text.strip_suffix('\n').unwrap_or(&text);
    let mut rows = vec![vec![String::new()]];
    let mut symbols = text.chars().peekable();
    let mut is_quoted = false;
    let mut is_start = true;
    while let Some(symbol) = symbols.next() {
        let row = rows.last_mut().expect("строка есть всегда");
        let cell = row.last_mut().expect("ячейка есть всегда");
        match symbol {
            '"' if is_quoted && symbols.peek() == Some(&'"') => {
                symbols.next();
                cell.push('"');
            }
            '"' if is_quoted => is_quoted = false,
            '"' if is_start => is_quoted = true,
            '\t' if !is_quoted => {
                row.push(String::new());
                is_start = true;
                continue;
            }
            '\n' if !is_quoted => {
                rows.push(vec![String::new()]);
                is_start = true;
                continue;
            }
            symbol => cell.push(symbol),
        }
        is_start = false;
    }
    let width = rows.iter().map(Vec::len).max().unwrap_or(0);
    rows.iter_mut()
        .for_each(|row| row.resize(width, String::new()));
    rows
}

#[cfg(test)]
mod tests {
    use super::split;

    #[test]
    fn clipboard_text_becomes_cells() {
        assert_eq!(split("1\t2\r\n3\n"), [["1", "2"], ["3", ""]]);
        assert_eq!(
            split("\"а\nб\"\t\"он \"\"сам\"\"\""),
            [["а\nб", "он \"сам\""]]
        );
        assert_eq!(split("5\" диск"), [["5\" диск"]]);
    }
}
