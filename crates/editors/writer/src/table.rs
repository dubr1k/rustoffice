//! Вставка и удаление строк и столбцов таблицы.
//!
//! Строка и столбец помнят свой номер в исходном файле, поэтому сдвиг соседей
//! не превращает их ячейки в новые.
use crate::{
    Document, EditError, Fragment, Operation, Paragraph, Place, Position, Selection, Table,
    WriterTransaction,
};
use ro_i18n::Phrase;
use ro_session::Model;

mod alignment;
mod borders;
mod cells;
mod edges;
mod headings;
mod merge;
mod merged_lines;
mod nested;
mod whole;

pub use borders::{BorderSide, BorderStyle, TableBorders};
pub use cells::{CellArea, CellPlace, CellsContent};
pub use edges::{CellAlign, CellLook, Edge, Edges, StyleParts, TableEdges, TablePart, TableStyle};
pub use whole::TableContent;

/// Предел Word для столбцов. Строки ограничены здравым размером документа.
const MAX_COLUMNS: u32 = 63;
const MAX_ROWS: u32 = 32_767;
/// Наименьшая ширина столбца в двадцатых долях пункта, как при ручной правке.
const MIN_WIDTH: u32 = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Axis {
    Rows,
    Columns,
}

/// Связь строки или столбца с исходным файлом.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct TableLine {
    /// Номер в исходной таблице. У новых его нет.
    pub origin: Option<u32>,
    /// Исходный образец новой строки или столбца.
    pub template: Option<u32>,
    /// Строка повторяется в начале каждой страницы, пока идёт первой подряд.
    pub is_heading: bool,
}

impl TableLine {
    pub fn original(index: u32) -> Self {
        Self {
            origin: Some(index),
            ..Self::default()
        }
    }

    /// Новый ряд перед `at` по образцу `near`. Повтор заголовка продолжается,
    /// только если следом идёт строка заголовка.
    fn added(lines: &[Self], at: u32, near: u32) -> Self {
        Self {
            origin: None,
            template: lines[near as usize].source(),
            is_heading: lines.get(at as usize).is_some_and(|line| line.is_heading),
        }
    }

    pub fn source(self) -> Option<u32> {
        self.origin.or(self.template)
    }
}

/// Вставляемая строка или столбец вместе с абзацами.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct LineContent {
    pub table: usize,
    pub axis: Axis,
    pub index: u32,
    pub line: TableLine,
    /// Места абзацев в готовом документе по возрастанию.
    pub paragraphs: Vec<(usize, Paragraph)>,
    /// Ширины всех столбцов после вставки.
    pub widths: Vec<u32>,
}

fn protected() -> EditError {
    EditError::Structure(Phrase::new(
        "Таблица с вложенными таблицами, исправлениями структуры или неровной сеткой защищена",
        "Tables with nested tables, tracked structure changes or an uneven grid are protected",
    ))
}

fn outside() -> EditError {
    EditError::Structure(Phrase::new(
        "в таблице нет такой строки или столбца",
        "the table has no such row or column",
    ))
}

impl Table {
    pub fn count(&self, axis: Axis) -> u32 {
        match axis {
            Axis::Rows => self.rows,
            Axis::Columns => self.columns,
        }
    }

    pub fn lines(&self, axis: Axis) -> &[TableLine] {
        match axis {
            Axis::Rows => &self.row_lines,
            Axis::Columns => &self.column_lines,
        }
    }

    fn is_regular(&self) -> bool {
        !self.protected_structure
            && self.nested == 0
            && self.widths.len() == self.columns as usize
            && self.row_lines.len() == self.rows as usize
            && self.column_lines.len() == self.columns as usize
    }

    fn change(&mut self, axis: Axis) -> (&mut u32, &mut Vec<TableLine>) {
        match axis {
            Axis::Rows => (&mut self.rows, &mut self.row_lines),
            Axis::Columns => (&mut self.columns, &mut self.column_lines),
        }
    }
}

/// Номер строки или столбца, если абзац стоит в этой таблице.
fn coordinate(place: &mut Place, number: usize, axis: Axis) -> Option<&mut u32> {
    match place {
        Place::Cell { table, row, column } if *table as usize == number => Some(match axis {
            Axis::Rows => row,
            Axis::Columns => column,
        }),
        _ => None,
    }
}

impl Document {
    fn regular_table(&self, number: usize) -> Result<&Table, EditError> {
        let table = self.tables.get(number).ok_or_else(outside)?;
        table.is_regular().then_some(table).ok_or_else(protected)
    }

    /// Таблица, строки которой можно сдвигать без перестройки ячеек.
    fn plain_table(&self, number: usize) -> Result<&Table, EditError> {
        let table = self.regular_table(number)?;
        table
            .spans
            .is_empty()
            .then_some(table)
            .ok_or_else(protected)
    }

    /// Таблица, первая выделенная строка или столбец и их число. Объединённая
    /// ячейка выделяет все свои строки и столбцы.
    pub fn selected_lines(&self, selection: &Selection, axis: Axis) -> Option<(usize, u32, u32)> {
        let (number, anchor, head) = self.selected_cells(selection)?;
        let table = self.regular_table(number).ok()?;
        let whole = table
            .area_at(anchor.0, anchor.1)
            .join(&table.area_at(head.0, head.1));
        let (first, count) = whole.along(axis);
        Some((number, first, count))
    }

    /// Вставляет пустые строки или столбцы перед `at`. Оформление берётся у
    /// предыдущего. Ширина таблицы сохраняется: новые столбцы делят с образцом
    /// его ширину.
    pub fn insert_table_lines(
        &self,
        table: usize,
        axis: Axis,
        at: u32,
        count: u32,
    ) -> Result<WriterTransaction, EditError> {
        let known = self.regular_table(table)?;
        let limit = match axis {
            Axis::Rows => MAX_ROWS,
            Axis::Columns => MAX_COLUMNS,
        };
        if at > known.count(axis) || count == 0 {
            return Err(outside());
        }
        if known.count(axis).saturating_add(count) > limit {
            return Err(EditError::Structure(Phrase::new(
                "в таблице может быть до 63 столбцов и 32767 строк",
                "a table can have up to 63 columns and 32767 rows",
            )));
        }
        let share = match axis {
            Axis::Rows => 0,
            Axis::Columns => known.widths[at.saturating_sub(1) as usize] / (count + 1),
        };
        if axis == Axis::Columns && share < MIN_WIDTH {
            return Err(EditError::Structure(Phrase::new(
                "Столбец слишком узкий. Расширьте его: каждой части нужно хотя бы 10 пт",
                "The column is too narrow. Widen it first: every part needs at least 10 pt",
            )));
        }
        let mut work = self.clone();
        let mut operations = Vec::new();
        if !known.spans.is_empty() || !known.edges.vertical.is_empty() {
            let operation = self.insert_merged(table, axis, at, count, share)?;
            work.apply(&operation)?;
            operations.push(operation);
        }
        let single = if operations.is_empty() { count } else { 0 };
        for added in 0..single {
            let content = work.empty_line(table, axis, at, added, share)?;
            work.insert_line(&content)?;
            operations.push(Operation::InsertLine(Box::new(content)));
        }
        let label = match axis {
            Axis::Rows => Phrase::new("Новая строка таблицы", "Insert table row"),
            Axis::Columns => Phrase::new("Новый столбец таблицы", "Insert table column"),
        };
        let edit = WriterTransaction::new(label, operations);
        Ok(work.at_line(edit, table, axis, at))
    }

    pub fn remove_table_lines(
        &self,
        table: usize,
        axis: Axis,
        at: u32,
        count: u32,
    ) -> Result<WriterTransaction, EditError> {
        let known = self.regular_table(table)?;
        let total = known.count(axis);
        if count == 0 || at.checked_add(count).is_none_or(|end| end > total) {
            return Err(outside());
        }
        if count == total {
            return Err(EditError::Structure(Phrase::new(
                "в таблице должны остаться хотя бы одна строка и один столбец",
                "a table must keep at least one row and one column",
            )));
        }
        let mut work = self.clone();
        let mut operations = Vec::new();
        if !known.spans.is_empty() || !known.edges.vertical.is_empty() {
            let operation = self.remove_merged(table, axis, at, count)?;
            work.apply(&operation)?;
            operations.push(operation);
        }
        let single = if operations.is_empty() { count } else { 0 };
        for _ in 0..single {
            let mut widths = work.tables[table].widths.clone();
            if axis == Axis::Columns {
                // Освободившееся место получает сосед слева, у первого — справа.
                let freed = widths.remove(at as usize);
                widths[at.saturating_sub(1) as usize] += freed;
            }
            work.remove_line(table, axis, at, &widths)?;
            operations.push(Operation::RemoveLine {
                table,
                axis,
                index: at,
                widths,
            });
        }
        let label = match axis {
            Axis::Rows => Phrase::new("Удаление строки таблицы", "Delete table row"),
            Axis::Columns => Phrase::new("Удаление столбца таблицы", "Delete table column"),
        };
        let next = at.min(total - count - 1);
        let edit = WriterTransaction::new(label, operations);
        Ok(work.at_line(edit, table, axis, next))
    }

    /// Курсор встаёт в первую ячейку строки или столбца.
    fn at_line(
        &self,
        edit: WriterTransaction,
        table: usize,
        axis: Axis,
        at: u32,
    ) -> WriterTransaction {
        let (row, column) = match axis {
            Axis::Rows => (at, 0),
            Axis::Columns => (0, at),
        };
        let area = self.tables[table].area_at(row, column);
        match self.cell(table as u32, area.row, area.column).next() {
            Some(first) => edit.select(Selection::caret(Position::new(first.id, 0))),
            None => edit,
        }
    }

    /// Пустая строка или столбец по образцу соседа. `added` — сколько таких
    /// уже стоит начиная с `at`.
    fn empty_line(
        &self,
        number: usize,
        axis: Axis,
        at: u32,
        added: u32,
        share: u32,
    ) -> Result<LineContent, EditError> {
        let table = &self.tables[number];
        let index = at + added;
        // Перед первой строкой образец сдвигается вместе со вставками.
        let near = if at > 0 { at - 1 } else { added };
        let mut widths = table.widths.clone();
        if axis == Axis::Columns {
            widths[near as usize] -= share;
            widths.insert(index as usize, share);
        }
        let number = number as u32;
        let cell = |across: u32, line: u32| match axis {
            Axis::Rows => (line, across),
            Axis::Columns => (across, line),
        };
        let across = match axis {
            Axis::Rows => table.columns,
            Axis::Columns => table.rows,
        };
        // Первые абзацы ячеек за одно чтение документа.
        let mut first = std::collections::HashMap::new();
        let mut last = std::collections::HashMap::new();
        for (at, paragraph) in self.paragraphs().iter().enumerate() {
            if let Place::Cell { table, row, column } = paragraph.place
                && table == number
            {
                first.entry((row, column)).or_insert(at);
                last.insert((row, column), at);
            }
        }
        // Новая строка стоит за последней ячейкой предыдущей, новый столбец —
        // за своей левой ячейкой.
        let start = |across: u32| match (axis, index) {
            (Axis::Rows, 0) => first.get(&(0, 0)).copied(),
            (Axis::Rows, _) => last.get(&(index - 1, table.columns - 1)).map(|at| at + 1),
            (Axis::Columns, 0) => first.get(&(across, 0)).copied(),
            (Axis::Columns, _) => last.get(&(across, index - 1)).map(|at| at + 1),
        };
        let mut paragraphs = Vec::new();
        for step in 0..across {
            let pattern = *first.get(&cell(step, near)).ok_or_else(protected)?;
            let pattern = &self.paragraphs()[pattern];
            let (row, column) = cell(step, index);
            let paragraph = Paragraph {
                id: crate::ParagraphId(self.next_id + step),
                place: Place::Cell {
                    table: number,
                    row,
                    column,
                },
                content: Fragment::default(),
                origin: None,
                template: pattern.origin.or(pattern.template),
                section: None,
                mark: None,
                ..pattern.clone()
            };
            // Каждая вставленная раньше ячейка сдвигает следующую на одну.
            let at = start(step).ok_or_else(protected)? + step as usize;
            paragraphs.push((at, paragraph));
        }
        Ok(LineContent {
            table: number as usize,
            axis,
            index,
            line: TableLine::added(table.lines(axis), index, near),
            paragraphs,
            widths,
        })
    }

    pub(crate) fn insert_line(&mut self, content: &LineContent) -> Result<Operation, EditError> {
        let LineContent {
            table: number,
            axis,
            index,
            line,
            paragraphs,
            widths,
        } = content;
        let table = self.plain_table(*number)?;
        let columns = table.columns as usize + usize::from(*axis == Axis::Columns);
        let is_placed = paragraphs.iter().enumerate().all(|(done, (at, _))| {
            *at <= self.paragraphs.len() + done && (done == 0 || paragraphs[done - 1].0 < *at)
        });
        let is_known = paragraphs.iter().any(|(_, p)| self.index_of(p.id).is_ok());
        if *index > table.count(*axis) || widths.len() != columns || !is_placed || is_known {
            return Err(outside());
        }
        for paragraph in &mut self.paragraphs {
            if let Some(at) = coordinate(&mut paragraph.place, *number, *axis)
                && *at >= *index
            {
                *at += 1;
            }
        }
        // Вставки идут по возрастанию, поэтому документ собирается за проход.
        let mut old = std::mem::take(&mut self.paragraphs).into_iter();
        let mut output = Vec::with_capacity(old.len() + paragraphs.len());
        for (at, paragraph) in paragraphs {
            output.extend(old.by_ref().take(at - output.len()));
            self.meet(paragraph.id);
            output.push(paragraph.clone());
        }
        output.extend(old);
        self.paragraphs = output;
        let table = &mut self.tables[*number];
        let (count, lines) = table.change(*axis);
        *count += 1;
        lines.insert(*index as usize, *line);
        Ok(Operation::RemoveLine {
            table: *number,
            axis: *axis,
            index: *index,
            widths: std::mem::replace(&mut table.widths, widths.clone()),
        })
    }

    pub(crate) fn remove_line(
        &mut self,
        number: usize,
        axis: Axis,
        index: u32,
        widths: &[u32],
    ) -> Result<Operation, EditError> {
        let table = self.plain_table(number)?;
        let columns = table.columns as usize - usize::from(axis == Axis::Columns);
        let count = table.count(axis);
        if index >= count || count == 1 || widths.len() != columns {
            return Err(outside());
        }
        let inside = |paragraph: &Paragraph| {
            let mut place = paragraph.place;
            coordinate(&mut place, number, axis).is_some_and(|at| *at == index)
        };
        for paragraph in self.paragraphs.iter().filter(|p| inside(p)) {
            crate::operation::check_content(paragraph)?;
        }
        let mut removed = Vec::new();
        let mut kept = Vec::with_capacity(self.paragraphs.len());
        for (at, mut paragraph) in std::mem::take(&mut self.paragraphs).into_iter().enumerate() {
            if inside(&paragraph) {
                removed.push((at, paragraph));
                continue;
            }
            if let Some(at) = coordinate(&mut paragraph.place, number, axis)
                && *at > index
            {
                *at -= 1;
            }
            kept.push(paragraph);
        }
        self.paragraphs = kept;
        let table = &mut self.tables[number];
        let (count, lines) = table.change(axis);
        *count -= 1;
        let line = lines.remove(index as usize);
        Ok(Operation::InsertLine(Box::new(LineContent {
            table: number,
            axis,
            index,
            line,
            paragraphs: removed,
            widths: std::mem::replace(&mut table.widths, widths.to_vec()),
        })))
    }
}
