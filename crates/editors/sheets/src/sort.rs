//! Сортировка строк диапазона.
//!
//! Значение, формула и формат ячейки переезжают вместе. Всё, что привязано к
//! месту на листе и модели не подчиняется, останавливает сортировку до правки.

use std::collections::BTreeMap;
use std::sync::Arc;

use ro_calc::order::{Rank, RankedKey, sorted_order};
use ro_calc::syntax::{Expr, StructureEdit};
use ro_calc::{
    Cell, CellKey, ErrorKind, Formula, FormulaKind, MAX_ROWS, Range, Reordered, SheetId, Value,
};
use ro_i18n::Phrase;

use crate::{
    EditError, Operation, Selection, SheetLayout, SheetsTransaction, StructureChange, StyleId,
    Workbook,
};

const SORT: Phrase = Phrase::new("Сортировка", "Sort");
const MERGED: Phrase = Phrase::new(
    "объединённые ячейки, которые выходят за сортируемые строки или столбцы",
    "merged cells that reach outside the sorted rows or columns",
);
const PICTURE: Phrase = Phrase::new("рисунок", "a picture");
const FIGURE: Phrase = Phrase::new("фигура", "a shape");
const ARRAY: Phrase = Phrase::new(
    "формула массива или её результат",
    "an array formula or its result",
);
const UNREADABLE: Phrase = Phrase::new(
    "формула, которую RustOffice не распознал",
    "a formula that RustOffice did not understand",
);
const HIDDEN: Phrase = Phrase::new(
    "скрытые или отфильтрованные строки",
    "hidden or filtered rows",
);
const TABLE: Phrase = Phrase::new(
    "заголовок, итоги или граница таблицы, сортируйте только её строки данных",
    "the header, totals or edge of a table, sort only its data rows",
);
const TOTAL: Phrase = Phrase::new(
    "формула с итогом по другим строкам диапазона, выделите строки без неё",
    "a formula that totals other rows of the range, select the rows without it",
);
const EDGE: Phrase = Phrase::new(
    "ссылка формулы, которая вышла бы за край листа",
    "a formula reference that would leave the sheet",
);
const BESIDE: Phrase = Phrase::new(
    "данные рядом с выделением, строки разошлись бы. Выделите одну ячейку или все столбцы",
    "data next to the selection, its rows would come apart. Select one cell or all the columns",
);

/// Столбец листа, по которому сортируются строки.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SortKey {
    pub column: u32,
    pub descending: bool,
}

/// Что сортировать.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SortArea {
    pub range: Range,
    /// Первая строка — заголовки, она остаётся на месте.
    pub has_header: bool,
}

impl SortArea {
    /// Строки, которые меняются местами. `None`, если есть только заголовок.
    pub fn body(&self) -> Option<Range> {
        let mut body = self.range;
        body.start.row += u32::from(self.has_header);
        (body.start.row <= body.end.row).then_some(body)
    }
}

/// Часть листа, которую нельзя переставить без потерь. Находит её адаптер
/// файла: модель таких данных не хранит.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SortBarrier {
    pub sheet: SheetId,
    /// Место в открытом файле. `None` означает весь лист.
    pub range: Option<Range>,
    /// Значение ячейки при открытии, если помеха лежит в её содержимом. После
    /// ввода другого значения помехи больше нет.
    pub content: Option<Value>,
    pub reason: Phrase,
}

/// Состояние до сортировки, которое обратная перестановка не вернёт.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Sorted {
    cells: Reordered,
    /// Собственные форматы ячеек. Нужны, если у строк есть свои форматы.
    styles: Option<Vec<(Cell, StyleId)>>,
    links: Vec<crate::Hyperlink>,
    comments: Vec<crate::SheetComment>,
}

impl Workbook {
    /// Сортирует строки диапазона. Первый ключ главный, равные строки
    /// сохраняют взаимный порядок. Уже отсортированный диапазон даёт пустую
    /// правку.
    pub fn sort(
        &self,
        sheet: SheetId,
        area: SortArea,
        keys: &[SortKey],
    ) -> Result<SheetsTransaction, EditError> {
        let columns = area.range.start.column..=area.range.end.column;
        if let Some(key) = keys.iter().find(|key| !columns.contains(&key.column)) {
            return Err(EditError::SortColumn(key.column));
        }
        let Some(body) = area.body().and_then(|body| self.used(sheet, body)) else {
            return Ok(SheetsTransaction::new(SORT, Vec::new()));
        };
        self.check_sort(sheet, body)?;
        let blocks = self.blocks(sheet, body);
        let ranked: Vec<RankedKey> = keys
            .iter()
            .map(|key| {
                let shown = self.shown_in(sheet, body, key.column);
                let ranks = blocks.iter().map(|block| {
                    let row = body.start.row + block.start as u32;
                    let cell = shown.get(&row).copied();
                    self.rank(sheet, cell.unwrap_or(Cell::new(row, key.column)))
                });
                (ranks.collect(), key.descending)
            })
            .collect();
        let order = sorted_order(blocks.len(), &ranked);
        let order: Vec<usize> = order
            .into_iter()
            .flat_map(|block| blocks[block].clone())
            .collect();
        if order.iter().enumerate().all(|(to, from)| to == *from) {
            return Ok(SheetsTransaction::new(SORT, Vec::new()));
        }
        let order: Arc<[u32]> = order.into_iter().map(|from| from as u32).collect();
        self.check_shift(sheet, body, &order)?;
        let operation = Operation::SortRows {
            sheet,
            range: body,
            order,
            undo: None,
        };
        Ok(SheetsTransaction::single(SORT, operation))
    }

    fn rank(&self, sheet: SheetId, cell: Cell) -> Rank {
        match self.book.value(CellKey::new(sheet, cell)) {
            // При сортировке листа Excel считает все ошибки равными.
            Value::Error(_) => Rank::new(&Value::Error(ErrorKind::Null)),
            value => Rank::new(&value),
        }
    }

    fn merged_in(&self, sheet: SheetId, range: Range) -> impl Iterator<Item = Range> {
        let layout = self.layout(sheet).into_iter();
        let merged = layout.flat_map(|layout| layout.merged.iter().copied());
        merged.filter(move |known| known.intersection(&range).is_some())
    }

    /// Строки, которые переезжают вместе: их связывают объединения. Место
    /// такого блока определяет его первая строка.
    fn blocks(&self, sheet: SheetId, body: Range) -> Vec<std::ops::Range<usize>> {
        let count = body.rows() as usize;
        let mut is_tied = vec![false; count];
        for range in self.merged_in(sheet, body) {
            let first = (range.start.row - body.start.row) as usize;
            is_tied[first + 1..first + range.rows() as usize].fill(true);
        }
        let mut starts: Vec<usize> = (0..count).filter(|row| !is_tied[*row]).collect();
        starts.push(count);
        starts.windows(2).map(|pair| pair[0]..pair[1]).collect()
    }

    /// Ячейки, которые показывает столбец там, где он входит в объединения.
    fn shown_in(&self, sheet: SheetId, body: Range, column: u32) -> BTreeMap<u32, Cell> {
        let columns = |range: &Range| (range.start.column..=range.end.column).contains(&column);
        let merged = self.merged_in(sheet, body).filter(columns);
        merged
            .flat_map(|range| (range.start.row..=range.end.row).map(move |row| (row, range.start)))
            .collect()
    }

    /// Часть диапазона с данными и оформлением: пустые строки ниже данных и
    /// так стоят в конце.
    pub(crate) fn used(&self, sheet: SheetId, range: Range) -> Option<Range> {
        let extent = self.book.sheet(sheet)?.extent();
        let styled = self.layout(sheet)?.styles.keys();
        let styled = styled.filter(|cell| range.contains(**cell));
        let column = styled.map(|cell| cell.column).max().unwrap_or(0);
        // Объединение занимает строки, даже если они пусты.
        let mut last = Cell::new(extent.row, extent.column.max(column));
        for merged in self.merged_in(sheet, range) {
            last.row = last.row.max(merged.end.row);
            last.column = last.column.max(merged.end.column);
        }
        let end = Cell::new(
            range.end.row.min(last.row),
            range.end.column.min(last.column),
        );
        let is_empty = end.row < range.start.row || end.column < range.start.column;
        (!is_empty).then_some(Range { end, ..range })
    }

    /// Что отсортирует команда окна. Одна ячейка означает таблицу или связную
    /// область вокруг неё, несколько ячеек — сами себя.
    pub fn sort_area(&self, selection: &Selection) -> Result<SortArea, EditError> {
        let sheet = selection.sheet;
        let data = self.book.sheet(sheet);
        let data = data.ok_or(EditError::Book(ro_calc::BookError::UnknownSheet))?;
        let chosen = selection.range();
        let table = |range: &Range| {
            let mut tables = self.book.tables().iter();
            tables.find(|table| {
                table.sheet == sheet && table.range.intersection(range) == Some(*range)
            })
        };
        if chosen.is_single() {
            if let Some(table) = table(&chosen) {
                let mut range = table.range;
                range.end.row -= u32::from(table.has_totals);
                let has_header = table.has_header;
                return Ok(SortArea { range, has_header });
            }
            let range = data.region(selection.active);
            let has_header = self.has_header(sheet, range);
            return Ok(SortArea { range, has_header });
        }
        let range = self.used(sheet, chosen).unwrap_or(chosen);
        let left = range.start.column.checked_sub(1);
        let right = Some(range.end.column + 1).filter(|column| *column < ro_calc::MAX_COLUMNS);
        for column in left.into_iter().chain(right) {
            let side = Range {
                start: Cell::new(range.start.row, column),
                end: Cell::new(range.end.row, column),
            };
            if data.has_content(side) {
                return Err(self.unsortable(sheet, Some(side), BESIDE));
            }
        }
        let has_header = match table(&range) {
            Some(table) => table.has_header && table.range.start.row == range.start.row,
            None => self.has_header(sheet, range),
        };
        Ok(SortArea { range, has_header })
    }

    /// Похожа ли первая строка на заголовки: она закреплена, либо в ней только
    /// текст, а ниже другие данные или другое оформление.
    pub(crate) fn has_header(&self, sheet: SheetId, range: Range) -> bool {
        if range.rows() < 2 {
            return false;
        }
        let first = range.start.row;
        let layout = self.layout(sheet);
        if layout.is_some_and(|layout| layout.frozen.row == first + 1) {
            return true;
        }
        let cells = |row: u32| {
            let columns = range.start.column..=range.end.column;
            let keys = columns.map(move |column| CellKey::new(sheet, Cell::new(row, column)));
            keys.filter(|key| !self.book.value(*key).is_blank())
        };
        let is_title = |key: CellKey| {
            matches!(self.book.value(key), Value::Text(_)) && self.book.formula(key).is_none()
        };
        if cells(first).next().is_none() || !cells(first).all(is_title) {
            return false;
        }
        let is_bold = |key: CellKey| self.format(key).bold;
        cells(first + 1).any(|key| !matches!(self.book.value(key), Value::Text(_)))
            || (cells(first).all(is_bold) && !cells(first + 1).all(is_bold))
    }

    fn unsortable(&self, sheet: SheetId, range: Option<Range>, reason: Phrase) -> EditError {
        let place = match range {
            Some(range) => {
                let start = self.address(CellKey::new(sheet, range.start));
                match range.is_single() {
                    true => start,
                    false => format!("{start}:{}", range.end),
                }
            }
            None => {
                let data = self.book.sheet(sheet);
                data.map(|sheet| sheet.name.clone()).unwrap_or_default()
            }
        };
        EditError::Unsortable { place, reason }
    }

    /// Ищет всё, что перестановка строк исказила бы.
    fn check_sort(&self, sheet: SheetId, body: Range) -> Result<(), EditError> {
        let refuse = |range: Range, reason| Err(self.unsortable(sheet, Some(range), reason));
        for barrier in self.barriers.iter().filter(|known| known.sheet == sheet) {
            let Some(range) = barrier.range else {
                return Err(self.unsortable(sheet, None, barrier.reason));
            };
            let Some(range) = self.place_now(sheet, range) else {
                continue;
            };
            let is_present = barrier
                .content
                .as_ref()
                .is_none_or(|known| self.book.value(CellKey::new(sheet, range.start)) == *known);
            if is_present && range.intersection(&body).is_some() {
                return refuse(range, barrier.reason);
            }
        }
        if self.has_pivot(sheet, body) {
            return refuse(body, crate::pivot::PIVOT);
        }
        // Рисунок относится к строке, в которой его левый верхний угол.
        let mut pictures = self.pictures(sheet).iter();
        if let Some(own) = pictures.find(|own| body.contains(own.cell())) {
            return refuse(Range::cell(own.cell()), PICTURE);
        }
        let mut figures = self.figures(sheet).iter();
        if let Some(own) = figures.find(|own| body.contains(own.cell())) {
            return refuse(Range::cell(own.cell()), FIGURE);
        }
        if let Some(layout) = self.layout(sheet) {
            if layout
                .filter
                .as_ref()
                .is_some_and(|f| f.range.intersection(&body).is_some())
            {
                return refuse(body, crate::filter::ACTIVE);
            }
            let mut merged = self.merged_in(sheet, body);
            if let Some(range) = merged.find(|range| range.intersection(&body) != Some(*range)) {
                return refuse(range, MERGED);
            }
        }
        for table in self.book.tables().iter().filter(|t| t.sheet == sheet) {
            let mut rows = table.range;
            rows.start.row += u32::from(table.has_header);
            rows.end.row = rows.end.row.saturating_sub(u32::from(table.has_totals));
            let is_inside = body.start.row >= rows.start.row && body.end.row <= rows.end.row;
            if table.range.intersection(&body).is_some() && !is_inside {
                return refuse(table.range, TABLE);
            }
        }
        let Some(data) = self.book.sheet(sheet) else {
            return Ok(());
        };
        let rows = body.start.row..=body.end.row;
        let hidden = data.hidden_rows.range(rows.clone());
        let mut hidden = hidden.chain(data.filtered_rows.range(rows));
        if let Some(row) = hidden.next() {
            let row = |column| Cell::new(*row, column);
            let place = Range::new(row(body.start.column), row(body.end.column));
            return refuse(place, HIDDEN);
        }
        for (cell, formula) in data.formulas() {
            let key = CellKey::new(sheet, cell);
            let spill = self.book.spill_range(key);
            if let Some(range) = spill.filter(|range| range.intersection(&body).is_some()) {
                return refuse(range, ARRAY);
            }
            if !body.contains(cell) {
                continue;
            }
            let is_array = matches!(formula.kind, FormulaKind::Array { .. })
                || self.book.value(key) == Value::Error(ErrorKind::Spill);
            if is_array {
                return refuse(Range::cell(cell), ARRAY);
            }
            if !is_readable(formula) {
                return refuse(Range::cell(cell), UNREADABLE);
            }
            if self.is_total(key, formula, body, &data.name) {
                return refuse(Range::cell(cell), TOTAL);
            }
        }
        Ok(())
    }

    /// Итог по нескольким другим строкам диапазона. Среди данных он сложил бы
    /// не те строки. Такая же формула в соседней строке означает столбец
    /// расчётов, например долю от суммы, его можно переставлять.
    fn is_total(&self, key: CellKey, formula: &Formula, body: Range, sheet: &str) -> bool {
        let row = key.cell.row;
        let mut is_total = false;
        formula.expr.visit(&mut |node| {
            let Expr::Reference(reference) = node else {
                return;
            };
            let is_home = reference.sheets.as_ref().is_none_or(|spec| {
                spec.book.is_none()
                    && spec.last.is_none()
                    && spec.first.to_lowercase() == sheet.to_lowercase()
            });
            let end = reference.end.unwrap_or(reference.start);
            let (Some(top), Some(bottom)) = (reference.start.row, end.row) else {
                return;
            };
            let columns = match (reference.start.column, end.column) {
                (Some(left), Some(right)) => {
                    (left.index.min(right.index), left.index.max(right.index))
                }
                _ => (0, ro_calc::MAX_COLUMNS - 1),
            };
            let area = Range {
                start: Cell::new(top.index.min(bottom.index), columns.0),
                end: Cell::new(top.index.max(bottom.index), columns.1),
            };
            let shared = area.intersection(&body);
            is_total |= is_home
                && shared.is_some_and(|shared| shared.rows() > 1)
                && !(area.start.row..=area.end.row).contains(&row);
        });
        if !is_total {
            return false;
        }
        let neighbours = [row.checked_sub(1), Some(row + 1)];
        let mut neighbours = neighbours
            .into_iter()
            .flatten()
            .map(|row| Cell::new(row, key.cell.column))
            .filter(|cell| body.contains(*cell));
        !neighbours.any(|cell| {
            let known = self.book.formula(CellKey::new(key.sheet, cell));
            let copied = self.book.formula_for(key, cell);
            known.zip(copied).is_some_and(|(a, b)| a.expr == b.expr)
        })
    }

    fn check_shift(&self, sheet: SheetId, body: Range, order: &[u32]) -> Result<(), EditError> {
        let Some(data) = self.book.sheet(sheet) else {
            return Ok(());
        };
        let mut place = vec![0u32; order.len()];
        for (to, from) in order.iter().enumerate() {
            place[*from as usize] = to as u32;
        }
        for (cell, formula) in data.formulas().filter(|(cell, _)| body.contains(*cell)) {
            let from = cell.row - body.start.row;
            let by = i64::from(place[from as usize]) - i64::from(from);
            if !formula.can_shift(by) {
                return Err(self.unsortable(sheet, Some(Range::cell(cell)), EDGE));
            }
        }
        Ok(())
    }

    /// Где область открытого файла находится сейчас.
    pub(crate) fn place_now(&self, sheet: SheetId, range: Range) -> Option<Range> {
        let mut edits = self.structure.iter().filter_map(|change| match change {
            StructureChange::Cells {
                sheet: id, edit, ..
            } if *id == sheet => Some(*edit),
            _ => None,
        });
        edits.try_fold(range, |range, edit: StructureEdit| edit.range(range))
    }

    pub(crate) fn apply_sort(
        &mut self,
        sheet: SheetId,
        range: Range,
        order: &Arc<[u32]>,
        undo: Option<&Sorted>,
    ) -> Result<Operation, EditError> {
        let back = undo.map(|sorted| &sorted.cells);
        let cells = self.book.reorder_rows(sheet, range, order, back)?;
        let inverse = crate::places(order);
        let layout = self.sheet_layout(sheet)?;
        let saved = undo.and_then(|sorted| sorted.styles.as_deref());
        let styles = move_styles(layout, range, &inverse, saved);
        for merged in &mut layout.merged {
            if range.contains(merged.start) {
                let rows = merged.end.row - merged.start.row;
                merged.start.row =
                    range.start.row + inverse[(merged.start.row - range.start.row) as usize];
                merged.end.row = merged.start.row + rows;
            }
        }
        let links = match undo {
            Some(sorted) => sorted.links.clone(),
            None => crate::link::reorder(&layout.links, range, &inverse),
        };
        let links = std::mem::replace(&mut layout.links, links);
        let comments = match undo {
            Some(sorted) => sorted.comments.clone(),
            None => crate::comment::reorder(&layout.comments, range, &inverse),
        };
        let comments = std::mem::replace(&mut layout.comments, comments);
        let undo = match undo {
            None => {
                self.structure.push(StructureChange::Sort {
                    sheet,
                    range,
                    order: Arc::clone(order),
                });
                Some(Box::new(Sorted {
                    cells,
                    styles,
                    links,
                    comments,
                }))
            }
            Some(_) => {
                self.structure.pop();
                None
            }
        };
        Ok(Operation::SortRows {
            sheet,
            range,
            order: inverse.into(),
            undo,
        })
    }
}

fn is_readable(formula: &Formula) -> bool {
    let mut is_readable = true;
    formula.expr.visit(&mut |node| {
        is_readable &= !matches!(node, Expr::Unparsed(_));
    });
    is_readable
}

/// Переставляет форматы ячеек. Если у строк есть собственные форматы, ячейка
/// уносит действующий: на новом месте строка дала бы ей другой. Тогда
/// возвращаются прежние форматы диапазона.
fn move_styles(
    layout: &mut SheetLayout,
    range: Range,
    place: &[u32],
    saved: Option<&[(Cell, StyleId)]>,
) -> Option<Vec<(Cell, StyleId)>> {
    let first = range.start.row;
    // Ключи карты упорядочены по строкам.
    let mut part = layout.styles.split_off(&Cell::new(first, 0));
    let mut below = match range.end.row + 1 {
        MAX_ROWS => BTreeMap::new(),
        next => part.split_off(&Cell::new(next, 0)),
    };
    let (own, beside): (BTreeMap<_, _>, BTreeMap<_, _>) = part
        .into_iter()
        .partition(|(cell, _)| range.contains(*cell));
    let rows = first..=range.end.row;
    let has_rows = layout.row_styles.range(rows.clone()).next().is_some();
    let target = |cell: Cell| Cell::new(first + place[(cell.row - first) as usize], cell.column);
    let mut moved: BTreeMap<Cell, StyleId> = match saved {
        Some(saved) => saved.iter().copied().collect(),
        None => own
            .iter()
            .map(|(cell, style)| (target(*cell), *style))
            .collect(),
    };
    if has_rows && saved.is_none() {
        for cell in range.cells().filter(|cell| !own.contains_key(cell)) {
            let (from, to) = (layout.inherited(cell), target(cell));
            if from != layout.inherited(to) {
                moved.insert(to, from);
            }
        }
    }
    layout.styles.extend(beside);
    layout.styles.append(&mut moved);
    layout.styles.append(&mut below);
    has_rows.then(|| own.into_iter().collect())
}
