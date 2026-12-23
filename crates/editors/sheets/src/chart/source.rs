//! Ряды из диапазона: где названия, где категории и как лежат данные.

use ro_calc::{Cell, CellKey, Range, SheetId, Value};
use ro_charts::{Chart, ChartKind, DataRange, Series};
use ro_i18n::{Phrase, tr};

use super::ChartObject;
use crate::{EditError, Workbook};

/// Рядов больше Excel в диаграмме не хранит.
pub(super) const MAX_SERIES: u32 = 255;

const EMPTY: Phrase = Phrase::new(
    "в диапазоне нет чисел для диаграммы",
    "the range has no numbers for a chart",
);
pub(super) const MANY: Phrase = Phrase::new(
    "в диаграмме может быть не больше 255 рядов",
    "a chart can have at most 255 series",
);

/// Как лежат ряды данных.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SeriesIn {
    Columns,
    Rows,
}

/// Диапазон, развёрнутый так, что ряды всегда идут столбцами.
struct Block<'a> {
    book: &'a Workbook,
    sheet: SheetId,
    range: Range,
    by: SeriesIn,
}

impl Block<'_> {
    /// Длина и число рядов.
    fn size(&self) -> (u32, u32) {
        let (rows, columns) = (self.range.rows(), self.range.columns());
        match self.by {
            SeriesIn::Columns => (rows, columns),
            SeriesIn::Rows => (columns, rows),
        }
    }

    fn cell(&self, along: u32, across: u32) -> CellKey {
        let start = self.range.start;
        let cell = match self.by {
            SeriesIn::Columns => Cell::new(start.row + along, start.column + across),
            SeriesIn::Rows => Cell::new(start.row + across, start.column + along),
        };
        CellKey::new(self.sheet, cell)
    }

    fn value(&self, along: u32, across: u32) -> Value {
        self.book.book.value(self.cell(along, across))
    }

    fn is_number(&self, along: u32, across: u32) -> bool {
        matches!(self.value(along, across), Value::Number(_))
    }

    fn is_text(&self, along: u32, across: u32) -> bool {
        matches!(self.value(along, across), Value::Text(_))
    }

    /// Первая строка — названия рядов.
    fn has_names(&self) -> bool {
        let (length, count) = self.size();
        if length < 2 {
            return false;
        }
        let first = u32::from(count > 1);
        // Годы в заголовках — числа. Их выдаёт пустой угол таблицы.
        let is_corner_empty = first == 1 && self.value(0, 0).is_blank();
        (first..count).any(|across| self.is_text(0, across))
            || is_corner_empty && (first..count).any(|across| self.is_number(0, across))
    }

    /// Первый столбец — подписи категорий.
    fn has_categories(&self, from: u32) -> bool {
        let (length, count) = self.size();
        if count < 2 {
            return false;
        }
        let is_label = |along| {
            let format = self.book.format(self.cell(along, 0));
            self.is_text(along, 0) || self.is_number(along, 0) && format.number.is_date()
        };
        let is_corner_empty = from == 1 && self.value(0, 0).is_blank();
        is_corner_empty || (from..length).any(is_label)
    }

    fn range<T>(&self, from: u32, to: u32, across: u32) -> DataRange<T> {
        let (start, end) = (self.cell(from, across).cell, self.cell(to, across).cell);
        DataRange {
            formula: Some(self.book.absolute(self.sheet, Range::new(start, end))),
            points: Vec::new(),
        }
    }
}

impl Workbook {
    /// Ссылка с именем листа и закреплёнными ячейками: `Итоги!$B$2:$B$4`.
    pub(super) fn absolute(&self, sheet: SheetId, range: Range) -> String {
        let name = self.book.sheet(sheet).map_or("", |own| own.name.as_str());
        let cell = |cell: Cell| {
            let column = ro_calc::column_name(cell.column);
            format!("${column}${}", cell.row + 1)
        };
        let area = match range.is_single() {
            true => cell(range.start),
            false => format!("{}:{}", cell(range.start), cell(range.end)),
        };
        format!("{}!{area}", ro_calc::syntax::quote_sheet(name))
    }

    /// Ряды диаграммы из диапазона. Одна ячейка означает заполненную область
    /// вокруг неё. Без `by` рядов меньше, чем точек.
    pub fn chart_series(
        &self,
        sheet: SheetId,
        range: Range,
        by: Option<SeriesIn>,
        kind: ChartKind,
    ) -> Result<Vec<Series>, EditError> {
        let data = self.book.sheet(sheet);
        let data = data.ok_or(EditError::Book(ro_calc::BookError::UnknownSheet))?;
        let range = match range.is_single() {
            true => data.region(range.start),
            false => range,
        };
        let range = self.used(sheet, range).ok_or(EditError::Rule(EMPTY))?;
        let by = by.unwrap_or(match range.rows() >= range.columns() {
            true => SeriesIn::Columns,
            false => SeriesIn::Rows,
        });
        let block = Block {
            book: self,
            sheet,
            range,
            by,
        };
        let (length, count) = block.size();
        let from = u32::from(block.has_names());
        let has_first = match kind.is_numeric() {
            true => count > 1,
            false => block.has_categories(from),
        };
        let first = u32::from(has_first);
        if count - first > MAX_SERIES * 2 {
            return Err(EditError::Rule(MANY));
        }
        let last = length - 1;
        let language = self.book.environment.language;
        let step = if kind == ChartKind::Bubble { 2 } else { 1 };
        let mut output = Vec::new();
        for across in (first..count).step_by(step) {
            // Столбец одного текста рядом быть не может.
            if !(from..=last).any(|along| block.is_number(along, across)) {
                continue;
            }
            let number = output.len() + 1;
            let mut series = Series {
                name: match from {
                    0 => DataRange {
                        formula: None,
                        points: vec![tr!(language, "Ряд {number}", "Series {number}")],
                    },
                    _ => block.range(0, 0, across),
                },
                values: block.range(from, last, across),
                ..Series::default()
            };
            if has_first {
                match kind.is_numeric() {
                    true => series.positions = block.range(from, last, 0),
                    false => series.categories = block.range(from, last, 0),
                }
            }
            if step == 2 {
                let size = if across + 1 < count {
                    across + 1
                } else {
                    across
                };
                series.sizes = block.range(from, last, size);
            }
            output.push(series);
        }
        if output.is_empty() {
            return Err(EditError::Rule(EMPTY));
        }
        if output.len() > MAX_SERIES as usize {
            return Err(EditError::Rule(MANY));
        }
        Ok(output)
    }

    /// Прямоугольник, из которого берутся все данные диаграммы.
    pub fn chart_range(&self, object: &ChartObject) -> Option<(SheetId, Range, SeriesIn)> {
        let home = self.layouts.iter().find(|layout| {
            let mut charts = layout.charts.iter();
            charts.any(|own| own.id == object.id)
        });
        let home = CellKey::new(home?.id, Cell::default());
        let formulas = |chart: &Chart| -> Vec<String> {
            let series = chart.series.iter().flat_map(|own| {
                let all = [
                    &own.name.formula,
                    &own.categories.formula,
                    &own.positions.formula,
                    &own.values.formula,
                    &own.sizes.formula,
                ];
                all.map(Clone::clone)
            });
            series.flatten().collect()
        };
        let mut found: Option<(SheetId, Range)> = None;
        for formula in formulas(&object.chart) {
            let cells = self.source_cells(&formula, home)?;
            for (index, key) in cells.iter().enumerate() {
                // Область прямоугольная: достаточно её краёв.
                if index != 0 && index + 1 != cells.len() {
                    continue;
                }
                let own = Range::cell(key.cell);
                found = Some(match found {
                    None => (key.sheet, own),
                    Some((sheet, range)) if sheet == key.sheet => {
                        let start = Cell::new(
                            range.start.row.min(own.start.row),
                            range.start.column.min(own.start.column),
                        );
                        let end = Cell::new(
                            range.end.row.max(own.end.row),
                            range.end.column.max(own.end.column),
                        );
                        (sheet, Range::new(start, end))
                    }
                    Some(_) => return None,
                });
            }
        }
        let (sheet, range) = found?;
        let values = object.chart.series.first()?.values.formula.as_deref()?;
        let cells = self.source_cells(values, home)?;
        let (first, last) = (cells.first()?.cell, cells.last()?.cell);
        let by = match first.row == last.row && first.column != last.column {
            true => SeriesIn::Rows,
            false => SeriesIn::Columns,
        };
        Some((sheet, range, by))
    }
}
