//! Команды пользователя. Каждая строит транзакцию и ничего не меняет сама.

use std::sync::Arc;

use ro_calc::syntax::anchor_references;
use ro_calc::{Cell, CellKey, Formula, FormulaKind, Range, SheetId, Value};
use ro_i18n::{Language, Phrase};

use crate::{
    CellFormat, Content, EditError, Entry, NumberFormat, Operation, Selection, SheetsTransaction,
    StyleId, Workbook, parse_entry,
};

/// Больше ячеек за одну правку обрабатывать нельзя: история хранит каждую.
pub(crate) const MAX_CELLS: u64 = 200_000;

const ENTER: Phrase = Phrase::new("Ввод в ячейку", "Cell entry");
const CLEAR: Phrase = Phrase::new("Очистка ячеек", "Clear cells");
const FILL: Phrase = Phrase::new("Заполнение", "Fill");
const FORMAT: Phrase = Phrase::new("Формат ячеек", "Cell format");
const NAME: Phrase = Phrase::new("Имя диапазона", "Defined name");

impl Workbook {
    /// Записывает набранный текст так, как его понял бы Excel.
    pub fn enter(
        &self,
        key: CellKey,
        text: &str,
        language: Language,
    ) -> Result<SheetsTransaction, EditError> {
        let entry = parse_entry(text, language, self.book.environment.now);
        let mut operations = Vec::new();
        let content = match entry {
            Entry::Empty => Content::Value(Value::Blank),
            Entry::Formula(text) => Content::Formula(self.parse_formula(key, &text, language)?),
            Entry::Value { value, format } => {
                // Собственный формат ячейки важнее подсказанного вводом.
                if let Some(code) = format
                    && self.format(key).number.is_general()
                {
                    let mut wanted = self.format(key).clone();
                    wanted.number = NumberFormat::new(code);
                    let style = self.intern(wanted, key, &mut operations);
                    operations.push(Operation::SetStyle {
                        key,
                        style: Some(style),
                    });
                }
                Content::Value(value)
            }
        };
        operations.push(Operation::SetCell { key, content });
        Ok(SheetsTransaction::new(ENTER, operations).select(Selection::cell(key)))
    }

    pub fn parse_formula(
        &self,
        key: CellKey,
        text: &str,
        language: Language,
    ) -> Result<Arc<Formula>, EditError> {
        let formula = Formula::parse(text, language, FormulaKind::Dynamic, key.cell)?;
        let formula = self.book.with_dots(Arc::new(formula), key.sheet);
        let formula = self.book.with_links(formula)?;
        Ok(self.book.with_table_name(formula, key))
    }

    /// Задаёт имя книги. Пустой текст удаляет его. Ссылка без `$` зависела бы
    /// от ячейки, где имя использовано, поэтому адреса становятся
    /// абсолютными, а ссылка без листа относится к первому листу.
    pub fn set_name(
        &self,
        name: &str,
        text: &str,
        language: Language,
    ) -> Result<SheetsTransaction, EditError> {
        let formula = match text.trim().trim_start_matches('=') {
            "" => None,
            text => {
                let text = format!("={text}");
                let kind = FormulaKind::Dynamic;
                let formula = Formula::parse(&text, language, kind, Cell::default())?;
                let first = self.first_sheet().and_then(|sheet| self.book.sheet(sheet));
                let first = first.map_or("", |sheet| &sheet.name);
                let formula = self.book.with_links(Arc::new(formula))?;
                let expr = anchor_references((*formula.expr).clone(), first);
                Some(Formula::from_expr(expr, kind).source)
            }
        };
        let operation = Operation::SetName {
            name: name.to_owned(),
            scope: None,
            formula,
        };
        Ok(SheetsTransaction::single(NAME, operation))
    }

    /// Пересчитывает книгу по требованию пользователя.
    /// `now` — текущее время для функций вроде СЕГОДНЯ, без него оно прежнее.
    pub fn calculate(&self, all: bool, now: Option<f64>) -> SheetsTransaction {
        SheetsTransaction::single(
            Phrase::new("Пересчёт", "Calculate"),
            Operation::Calculate { all, now },
        )
    }

    /// Записывает готовое значение без распознавания текста.
    pub fn set_value(&self, key: CellKey, value: Value) -> SheetsTransaction {
        let content = Content::Value(value);
        SheetsTransaction::single(ENTER, Operation::SetCell { key, content })
            .select(Selection::cell(key))
    }

    /// Удаляет содержимое, оставляя оформление.
    pub fn clear(&self, selection: &Selection) -> Result<SheetsTransaction, EditError> {
        self.clear_ranges(selection, &[])
    }

    /// Одним действием очищает объединение областей. Обходим только заполненные
    /// ячейки листа, чтобы пересечения не попали в операцию дважды.
    pub fn clear_ranges(
        &self,
        selection: &Selection,
        extra: &[Range],
    ) -> Result<SheetsTransaction, EditError> {
        let operations = self
            .selected_values(selection, extra)
            .map(|(key, _)| key)
            // Значение в области разлива принадлежит другой ячейке.
            .filter(|key| self.book.view(*key).spilled_from.is_none())
            .map(|key| Operation::SetCell {
                key,
                content: Content::Value(Value::Blank),
            })
            .collect();
        Ok(SheetsTransaction::new(CLEAR, operations).select(*selection))
    }

    /// Копирует содержимое и формат активной ячейки на весь диапазон.
    /// Относительные ссылки сдвигаются.
    pub fn fill(&self, selection: &Selection) -> Result<SheetsTransaction, EditError> {
        self.copy(selection.key(), selection.sheet, selection.range())
            .map(|transaction| transaction.select(*selection))
    }

    pub fn copy(
        &self,
        from: CellKey,
        sheet: SheetId,
        target: Range,
    ) -> Result<SheetsTransaction, EditError> {
        limit(target)?;
        let source = self.book.view(from);
        let style = self
            .layout(from.sheet)
            .and_then(|layout| layout.styles.get(&from.cell))
            .copied();
        let mut operations = Vec::new();
        for cell in target.cells() {
            let key = CellKey::new(sheet, cell);
            if key == from {
                continue;
            }
            let content = match &source.formula {
                Some(_) => match self.book.formula_for(from, cell) {
                    Some(formula) => Content::Formula(formula),
                    None => Content::Value(source.value.clone()),
                },
                None => Content::Value(source.value.clone()),
            };
            operations.push(Operation::SetCell { key, content });
            operations.push(Operation::SetStyle { key, style });
        }
        Ok(SheetsTransaction::new(FILL, operations))
    }

    /// Меняет оформление диапазона. Одинаковые исходные форматы дают один новый.
    pub fn restyle(
        &self,
        selection: &Selection,
        change: impl Fn(&mut CellFormat),
    ) -> Result<SheetsTransaction, EditError> {
        let range = selection.range();
        limit(range)?;
        let cells = range.cells().map(|cell| (cell, ()));
        let operations = self.restyle_cells(selection.sheet, cells, |(), format| change(format));
        Ok(SheetsTransaction::new(FORMAT, operations).select(*selection))
    }

    /// Меняет оформление ячеек, каждой по своему образцу. Одинаковые исходные
    /// форматы с одним образцом дают один новый.
    pub(crate) fn restyle_cells<T: Copy + PartialEq>(
        &self,
        sheet: SheetId,
        cells: impl Iterator<Item = (Cell, T)>,
        change: impl Fn(&T, &mut CellFormat),
    ) -> Vec<Operation> {
        let mut operations = Vec::new();
        let mut known: Vec<(StyleId, T, StyleId)> = Vec::new();
        for (cell, pattern) in cells {
            let key = CellKey::new(sheet, cell);
            let current = self.style(key);
            let same =
                |(from, with, _): &&(StyleId, T, StyleId)| *from == current && *with == pattern;
            let style = match known.iter().find(same) {
                Some((_, _, to)) => *to,
                None => {
                    let mut wanted = self.format(key).clone();
                    change(&pattern, &mut wanted);
                    let style = self.intern(wanted, key, &mut operations);
                    known.push((current, pattern, style));
                    style
                }
            };
            if style != current {
                operations.push(Operation::SetStyle {
                    key,
                    style: Some(style),
                });
            }
        }
        operations
    }

    /// Находит такой же формат или добавляет новый в эту же транзакцию.
    pub(crate) fn intern(
        &self,
        mut wanted: CellFormat,
        key: CellKey,
        operations: &mut Vec<Operation>,
    ) -> StyleId {
        let base = self.style(key);
        wanted.origin = self.format(key).origin.or(Some(base));
        let same = |known: &CellFormat| {
            let mut known = known.clone();
            let origin = known.origin;
            known.origin = wanted.origin;
            // Исходные форматы различаются свойствами, которых модель не видит.
            known == wanted && origin == wanted.origin
        };
        if same(self.format(key)) || *self.format(key) == wanted {
            return base;
        }
        let added = || {
            operations.iter().filter_map(|operation| match operation {
                Operation::AddFormat { format, .. } => Some(&**format),
                _ => None,
            })
        };
        if let Some(index) = self.formats.iter().chain(added()).position(same) {
            return StyleId(index as u32);
        }
        let index = StyleId((self.formats.len() + added().count()) as u32);
        operations.push(Operation::AddFormat {
            at: index,
            format: Box::new(wanted),
        });
        index
    }

    /// Ячейки объединения областей, каждую возвращаем один раз даже при пересечении.
    pub fn selected_values<'a>(
        &'a self,
        selection: &Selection,
        extra: &'a [Range],
    ) -> impl Iterator<Item = (CellKey, &'a Value)> + 'a {
        let sheet = selection.sheet;
        let active = selection.range();
        self.book
            .sheet(sheet)
            .into_iter()
            .flat_map(|data| data.values())
            .filter(move |(cell, _)| {
                active.contains(*cell) || extra.iter().any(|r| r.contains(*cell))
            })
            .map(move |(cell, value)| (CellKey::new(sheet, cell), value))
    }

    /// Занятые ячейки диапазона.
    pub(crate) fn occupied(&self, sheet: SheetId, range: Range) -> Vec<CellKey> {
        let Some(data) = self.book.sheet(sheet) else {
            return Vec::new();
        };
        data.values()
            .filter(|(cell, _)| range.contains(*cell))
            .map(|(cell, _)| CellKey::new(sheet, cell))
            .collect()
    }

    /// Граница данных в заданном направлении, как Ctrl со стрелкой.
    pub fn data_edge(&self, key: CellKey, down: i64, right: i64) -> Cell {
        let filled = |cell: Cell| !self.book.value(CellKey::new(key.sheet, cell)).is_blank();
        let step = |cell: Cell| {
            let row = u32::try_from(i64::from(cell.row) + down).ok()?;
            let column = u32::try_from(i64::from(cell.column) + right).ok()?;
            (row < ro_calc::MAX_ROWS && column < ro_calc::MAX_COLUMNS)
                .then_some(Cell::new(row, column))
        };
        let Some(next) = step(key.cell) else {
            return key.cell;
        };
        let extent = self
            .book
            .sheet(key.sheet)
            .map(ro_calc::SheetData::extent)
            .unwrap_or_default();
        let beyond = |cell: Cell| {
            (down > 0 && cell.row > extent.row) || (right > 0 && cell.column > extent.column)
        };
        let inside = filled(key.cell) && filled(next);
        let mut cell = next;
        loop {
            let Some(ahead) = step(cell) else { return cell };
            if beyond(cell) {
                // Дальше пусто до самого края листа.
                return match (down, right) {
                    (0, _) => Cell::new(cell.row, ro_calc::MAX_COLUMNS - 1),
                    _ => Cell::new(ro_calc::MAX_ROWS - 1, cell.column),
                };
            }
            let stop = if inside { !filled(ahead) } else { filled(cell) };
            if stop {
                return cell;
            }
            cell = ahead;
        }
    }
}

pub(crate) fn limit(range: Range) -> Result<(), EditError> {
    if u64::from(range.rows()) * u64::from(range.columns()) > MAX_CELLS {
        return Err(EditError::TooManyCells(range));
    }
    Ok(())
}
