//! Сводная диаграмма: ряды по столбцам сводной, точки без строк с итогами.

use std::collections::{BTreeSet, HashMap};

use ro_calc::{Cell, CellKey, Range, SheetId};
use ro_charts::{Chart, ChartKind, DataRange, Series};
use ro_i18n::Phrase;

use super::source::{MANY, MAX_SERIES};
use super::{ChartId, ChartObject};
use crate::pivot::{LineKind, PivotShow, PivotTable};
use crate::{EditError, Operation, PivotId, Workbook};

const KIND: Phrase = Phrase::new(
    "сводная диаграмма не бывает точечной, пузырьковой или биржевой",
    "a pivot chart cannot be a scatter, bubble or stock chart",
);

/// Ячейка точки. Подпись у сводной собирается из всех уровней группы.
#[derive(Debug, Clone, PartialEq)]
pub struct SourcePoint {
    pub key: CellKey,
    pub label: Option<String>,
}

/// Какие строки и столбцы сводной попадают на диаграмму.
pub(super) struct PivotMap {
    sheet: SheetId,
    range: Range,
    /// Первая ячейка со значением.
    corner: Cell,
    rows: Vec<(u32, String)>,
    columns: Vec<(u32, String)>,
}

impl PivotMap {
    /// Точки ссылки. Чужие сводной ячейки остаются как есть.
    fn points(&self, cells: Vec<CellKey>) -> Vec<SourcePoint> {
        let plain = |key| SourcePoint { key, label: None };
        let is_own = |key: &CellKey| key.sheet == self.sheet && self.range.contains(key.cell);
        if !cells.iter().all(is_own) {
            return cells.into_iter().map(plain).collect();
        }
        let titled = |lines: &[(u32, String)], used: BTreeSet<u32>, cell: &dyn Fn(u32) -> Cell| {
            let lines = lines.iter().filter(|(line, _)| used.contains(line));
            let points = lines.map(|(line, title)| SourcePoint {
                key: CellKey::new(self.sheet, cell(*line)),
                label: Some(title.clone()),
            });
            points.collect()
        };
        let is_header = |key: &CellKey| key.cell.row < self.corner.row;
        let is_label = |key: &CellKey| key.cell.column < self.corner.column;
        if cells.iter().all(|key| is_header(key) && !is_label(key)) {
            let used = cells.iter().map(|key| key.cell.column).collect();
            let row = self.corner.row - 1;
            return titled(&self.columns, used, &|column| Cell::new(row, column));
        }
        if cells.iter().all(|key| is_label(key) && !is_header(key)) {
            let used = cells.iter().map(|key| key.cell.row).collect();
            let column = self.corner.column - 1;
            return titled(&self.rows, used, &|row| Cell::new(row, column));
        }
        let is_shown = |key: &CellKey| self.rows.iter().any(|(row, _)| *row == key.cell.row);
        cells.into_iter().filter(is_shown).map(plain).collect()
    }
}

impl ChartObject {
    /// Диаграмма остаётся с последними значениями и больше не зависит от
    /// сводной.
    pub(crate) fn unlink(&mut self) {
        fn freeze<T>(data: &mut DataRange<T>) {
            data.formula = None;
        }
        self.pivot = None;
        for series in &mut self.chart.series {
            freeze(&mut series.name);
            freeze(&mut series.categories);
            freeze(&mut series.positions);
            freeze(&mut series.values);
            freeze(&mut series.sizes);
        }
    }
}

pub(super) fn check_kind(kind: ChartKind) -> Result<(), EditError> {
    match kind.is_numeric() || kind == ChartKind::Stock {
        true => Err(EditError::Rule(KIND)),
        false => Ok(()),
    }
}

impl Workbook {
    fn pivot_map(&self, sheet: SheetId, pivot: &PivotTable) -> Option<PivotMap> {
        let corner = Cell::new(
            pivot.range.start.row + pivot.header_rows,
            pivot.range.start.column + pivot.label_columns,
        );
        // Расстановка незнакомой сводной может не совпасть с её областью.
        let is_whole = pivot.lock.is_none()
            && corner.row > 0
            && pivot.header_rows as usize + pivot.row_lines.len() <= pivot.range.rows() as usize
            && pivot.label_columns as usize + pivot.column_lines.len()
                <= pivot.range.columns() as usize;
        if !is_whole {
            return None;
        }
        let title = |axis: &[usize], path: &[usize]| {
            let items = axis.iter().zip(path).filter_map(|(field, item)| {
                let field = pivot.fields.get(*field)?;
                Some(self.pivot_item(field, field.items.get(*item)?))
            });
            items.collect::<Vec<_>>().join(" - ")
        };
        let lines = &pivot.row_lines;
        let is_split = pivot.splits_rows();
        let is_group = |index: usize| {
            let own = &lines[index].path;
            let next = lines.get(index + 1);
            next.is_some_and(|next| next.path.len() > own.len() && next.path.starts_with(own))
        };
        let rows = lines
            .iter()
            .enumerate()
            .filter(|(index, line)| {
                let is_item = line.kind == LineKind::Item && !line.is_title;
                is_item && (is_split || !is_group(*index))
            })
            .map(|(index, line)| {
                let row = corner.row + index as u32;
                let title = match pivot.rows.is_empty() {
                    true => {
                        let cell = Cell::new(row, pivot.range.start.column);
                        self.source_label(CellKey::new(sheet, cell))
                    }
                    false => {
                        let name = pivot.values.get(line.value).filter(|_| is_split);
                        let name = name.map(|own| own.name.clone());
                        let parts = [Some(title(&pivot.rows, &line.path)), name];
                        parts.into_iter().flatten().collect::<Vec<_>>().join(" - ")
                    }
                };
                (row, title)
            });
        let has_names = !is_split && (pivot.columns.is_empty() || pivot.values.len() > 1);
        let columns = (corner.column..)
            .zip(&pivot.column_lines)
            .filter(|(_, line)| line.kind == LineKind::Item)
            .map(|(column, line)| {
                let mut title = title(&pivot.columns, &line.path);
                let value = pivot.values.get(line.value).filter(|_| has_names);
                if let Some(value) = value {
                    if !title.is_empty() {
                        title.push_str(" - ");
                    }
                    title.push_str(&value.name);
                }
                (column, title)
            });
        Some(PivotMap {
            sheet,
            range: pivot.range,
            corner,
            rows: rows.collect(),
            columns: columns.collect(),
        })
    }

    /// Расстановка сводных, по которым построены диаграммы.
    pub(super) fn pivot_maps(&self) -> HashMap<PivotId, PivotMap> {
        let used: BTreeSet<PivotId> = self.charts().filter_map(|own| own.pivot).collect();
        let known = used.into_iter().filter_map(|id| {
            let (sheet, pivot) = self.pivot(id)?;
            Some((id, self.pivot_map(sheet, pivot)?))
        });
        known.collect()
    }

    pub(super) fn points_in(
        &self,
        map: Option<&PivotMap>,
        formula: &str,
        home: CellKey,
    ) -> Option<Vec<SourcePoint>> {
        let cells = self.source_cells(formula, home)?;
        Some(match map {
            Some(map) => map.points(cells),
            None => cells
                .into_iter()
                .map(|key| SourcePoint { key, label: None })
                .collect(),
        })
    }

    /// Точки ссылки на диаграмме, построенной по сводной `pivot`.
    pub fn chart_points(
        &self,
        pivot: Option<PivotId>,
        formula: &str,
        home: CellKey,
    ) -> Option<Vec<SourcePoint>> {
        let map = pivot.and_then(|id| {
            let (sheet, own) = self.pivot(id)?;
            self.pivot_map(sheet, own)
        });
        self.points_in(map.as_ref(), formula, home)
    }

    /// Ряды по столбцам сводной. Итоги на диаграмму не попадают. Вид рядов
    /// с теми же номерами сохраняется.
    pub(super) fn pivot_series(
        &self,
        sheet: SheetId,
        pivot: &PivotTable,
        known: &[Series],
    ) -> Result<Vec<Series>, EditError> {
        let map = match pivot.lock {
            Some(reason) => return Err(EditError::Locked(reason)),
            None => self.pivot_map(sheet, pivot),
        };
        let rows = map.as_ref().map_or(&[][..], |map| map.rows.as_slice());
        let (Some(map), Some((last, _))) = (&map, rows.last()) else {
            return Ok(vec![blank(pivot)]);
        };
        if pivot.values.is_empty() || map.columns.is_empty() {
            return Ok(vec![blank(pivot)]);
        }
        if map.columns.len() > MAX_SERIES as usize {
            return Err(EditError::Rule(MANY));
        }
        fn data<T>(book: &Workbook, sheet: SheetId, start: Cell, end: Cell) -> DataRange<T> {
            DataRange {
                formula: Some(book.absolute(sheet, Range::new(start, end))),
                points: Vec::new(),
            }
        }
        let (corner, start) = (map.corner, pivot.range.start);
        // Над названиями столбцов стоит строка с именем поля.
        let top = start.row + u32::from(pivot.header_rows > 1);
        let columns = map.columns.iter().enumerate();
        let output = columns.map(|(index, (column, _))| {
            let old = known.get(index).cloned().unwrap_or_default();
            let at = |row| Cell::new(row, *column);
            Series {
                name: data(self, sheet, at(top), at(corner.row - 1)),
                categories: match pivot.label_columns {
                    0 => DataRange::default(),
                    _ => {
                        let first = Cell::new(corner.row, start.column);
                        data(self, sheet, first, Cell::new(*last, corner.column - 1))
                    }
                },
                values: data(self, sheet, at(corner.row), at(*last)),
                positions: DataRange::default(),
                sizes: DataRange::default(),
                ..old
            }
        });
        Ok(output.collect())
    }

    /// Строит диаграмму по сводной заново.
    pub(super) fn plot_pivot(
        &self,
        chart: &mut Chart,
        sheet: SheetId,
        pivot: &PivotTable,
    ) -> Result<(), EditError> {
        check_kind(chart.kind)?;
        chart.series = self.pivot_series(sheet, pivot, &chart.series)?;
        chart.is_percent = pivot.values.first().is_some_and(|value| {
            let number = value.number.as_ref();
            number.map_or(value.show != PivotShow::Value, |own| {
                own.code().contains('%')
            })
        });
        if chart.check().is_err() {
            // Рядов стало меньше, и второй оси больше не с чем сочетаться.
            for own in &mut chart.series {
                own.is_secondary = false;
            }
            chart.check().map_err(EditError::Rule)?;
        }
        chart.fix_colors();
        Ok(())
    }

    /// Диаграммы, построенные по изменившимся сводным.
    pub(crate) fn follow_pivot_charts<'a>(
        &self,
        changed: impl Iterator<Item = (SheetId, &'a PivotTable)>,
        operations: &mut Vec<Operation>,
    ) -> Result<(), EditError> {
        let changed: HashMap<PivotId, (SheetId, &PivotTable)> =
            changed.map(|(sheet, own)| (own.id, (sheet, own))).collect();
        for layout in &self.layouts {
            let mut charts = layout.charts.clone();
            for own in &mut charts {
                let pivot = own.pivot.and_then(|id| changed.get(&id));
                if let Some((sheet, pivot)) = pivot {
                    self.plot_pivot(&mut own.chart, *sheet, pivot)?;
                }
            }
            if charts != layout.charts {
                operations.push(Operation::SetCharts {
                    sheet: layout.id,
                    charts,
                });
            }
        }
        Ok(())
    }

    /// Диаграммы удаляемой сводной остаются с последними значениями.
    pub(crate) fn leave_pivot_charts(&self, id: PivotId, operations: &mut Vec<Operation>) {
        for layout in &self.layouts {
            if layout.charts.iter().any(|own| own.pivot == Some(id)) {
                let mut charts = layout.charts.clone();
                let linked = charts.iter_mut().filter(|own| own.pivot == Some(id));
                linked.for_each(ChartObject::unlink);
                operations.push(Operation::SetCharts {
                    sheet: layout.id,
                    charts,
                });
            }
        }
    }

    /// Сводная, по которой построена диаграмма.
    pub fn chart_pivot(&self, id: ChartId) -> Option<&PivotTable> {
        let (_, own) = self.chart_place(id)?;
        Some(self.pivot(own.pivot?)?.1)
    }

    /// Ссылка на сводную из файла: `[Книга.xlsx]Отчёт!По городам`.
    pub fn pivot_by_source(&self, text: &str) -> Option<PivotId> {
        let text = text.rsplit_once(']').map_or(text, |(_, name)| name);
        let is_named = |(sheet, pivot): &(SheetId, &PivotTable)| {
            let sheet = self.book.sheet(*sheet).map_or("", |own| own.name.as_str());
            let plain = format!("{sheet}!{}", pivot.name);
            // Кавычки вокруг имени листа ставят не все программы.
            plain == text || plain == text.replacen('\'', "", 2)
        };
        self.pivots().find(is_named).map(|(_, pivot)| pivot.id)
    }

    /// Имя сводной вместе с листом, как его хранит файл.
    pub fn pivot_source_name(&self, id: PivotId) -> Option<String> {
        let (sheet, pivot) = self.pivot(id)?;
        let sheet = self.book.sheet(sheet)?;
        Some(format!("{}!{}", sheet.name, pivot.name))
    }

    /// Область подписей сводной. Нужна диаграмме, чей файл хранит подписи
    /// несколькими уровнями.
    pub fn pivot_categories(&self, id: PivotId) -> Option<String> {
        let (sheet, pivot) = self.pivot(id)?;
        let series = self.pivot_series(sheet, pivot, &[]).ok()?;
        series.into_iter().next()?.categories.formula
    }
}

/// Диаграмма сводной без значений пуста, но остаётся на листе.
fn blank(pivot: &PivotTable) -> Series {
    Series {
        name: DataRange {
            formula: None,
            points: vec![pivot.name.clone()],
        },
        ..Series::default()
    }
}
