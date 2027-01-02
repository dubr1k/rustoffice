//! Создание, правка и удаление диаграмм листа.

use ro_calc::{Cell, CellKey, Range, SheetId};
use ro_charts::{Chart, ChartChange, ChartKind, Side};
use ro_i18n::Phrase;

use super::pivot::check_kind;
use super::{ChartAnchor, ChartId, ChartObject, Corner, Placement, SeriesIn};
use crate::anchors::{check_anchor, moved, resized};
use crate::{EditError, Operation, SheetsTransaction, Workbook};

/// Размер новой диаграммы в пунктах.
const SIZE: (f64, f64) = (420.0, 260.0);

const UNKNOWN: Phrase = Phrase::new("такой диаграммы на листе нет", "no such chart on the sheet");

#[derive(Debug, Clone, PartialEq)]
pub enum ChartEdit {
    /// Новое место, посчитанное по экрану.
    Place(ChartAnchor),
    Move(Cell),
    /// Размер в пунктах. Диаграмма перестаёт тянуться вместе с ячейками.
    Size(f64, f64),
    Look(Box<ChartChange>),
    /// Другие исходные ячейки. Вид рядов с теми же номерами сохраняется.
    Data {
        sheet: SheetId,
        range: Range,
        by: Option<SeriesIn>,
    },
    Rename(String),
    Remove,
}

impl Workbook {
    pub fn charts_on(&self, sheet: SheetId) -> &[ChartObject] {
        self.layout(sheet)
            .map_or(&[], |layout| layout.charts.as_slice())
    }

    /// Лист, на котором стоит диаграмма, и она сама.
    pub fn chart_place(&self, id: ChartId) -> Option<(SheetId, &ChartObject)> {
        self.layouts.iter().find_map(|layout| {
            let found = layout.charts.iter().find(|own| own.id == id)?;
            Some((layout.id, found))
        })
    }

    /// Новая диаграмма по данным `range`. Без `at` она встаёт справа от них.
    pub fn insert_chart(
        &self,
        (source, range): (SheetId, Range),
        by: Option<SeriesIn>,
        change: &ChartChange,
        at: Option<CellKey>,
    ) -> Result<SheetsTransaction, EditError> {
        let kind = change.kind.unwrap_or_default();
        // По ячейкам сводной строится сводная диаграмма.
        // В файле Excel нет сводной по модели, и диаграмме не на что сослаться.
        let pivot = self.pivot_at(CellKey::new(source, range.start));
        let pivot = pivot.filter(|own| own.source != crate::PivotSource::Model);
        let series = match pivot {
            Some(own) => self.pivot_series(source, own, &[])?,
            None => self.chart_series(source, range, by, kind)?,
        };
        let plain = Chart {
            kind,
            varies: kind == ChartKind::Pie,
            legend: (series.len() > 1 || kind == ChartKind::Pie).then_some(Side::Bottom),
            is_percent: self.is_share(source, &series),
            series,
            accents: self.theme.accents.to_vec(),
            ..Chart::default()
        };
        let mut chart = plain.changed(change).map_err(EditError::Rule)?;
        match pivot {
            Some(own) => self.plot_pivot(&mut chart, source, own)?,
            None => chart.fix_colors(),
        }
        let at = at.unwrap_or_else(|| {
            let area = match range.is_single() {
                true => self
                    .book
                    .sheet(source)
                    .map_or(range, |sheet| sheet.region(range.start)),
                false => range,
            };
            let area = self.used(source, area).unwrap_or(area);
            let beside = Cell::new(area.start.row, area.end.column.saturating_add(2));
            let is_inside = beside.column + 6 < ro_calc::MAX_COLUMNS;
            CellKey::new(source, if is_inside { beside } else { area.start })
        });
        let mut charts = self.charts_on(at.sheet).to_vec();
        let known = self.free_chart();
        let name = (charts.len() + 1..)
            .map(|number| format!("Chart {number}"))
            .find(|name| !charts.iter().any(|own| own.name == *name));
        charts.push(ChartObject {
            id: ChartId(known),
            name: name.unwrap_or_default(),
            anchor: check_anchor(ChartAnchor::Sized {
                from: Corner {
                    cell: at.cell,
                    ..Corner::default()
                },
                width: SIZE.0,
                height: SIZE.1,
            })?,
            placement: Placement::Move,
            chart,
            pivot: pivot.map(|own| own.id),
            origin: None,
            place: None,
        });
        let sheet = at.sheet;
        let label = Phrase::new("Вставка диаграммы", "Insert chart");
        Ok(SheetsTransaction::single(
            label,
            Operation::SetCharts { sheet, charts },
        ))
    }

    /// Свободный номер диаграммы. Счёт идёт с единицы.
    pub fn free_chart(&self) -> u32 {
        self.lane.next(self.charts().map(|own| own.id.0).chain([0]))
    }

    /// Показывают ли исходные ячейки проценты.
    fn is_share(&self, home: SheetId, series: &[ro_charts::Series]) -> bool {
        let formula = series.first().and_then(|own| own.values.formula.as_deref());
        let home = CellKey::new(home, Cell::default());
        let cells = formula.and_then(|formula| self.source_cells(formula, home));
        let first = cells.and_then(|cells| cells.first().copied());
        first.is_some_and(|key| self.format(key).number.code().contains('%'))
    }

    pub fn edit_chart(
        &self,
        id: ChartId,
        edit: &ChartEdit,
    ) -> Result<SheetsTransaction, EditError> {
        let (sheet, _) = self.chart_place(id).ok_or(EditError::Rule(UNKNOWN))?;
        let mut charts = self.charts_on(sheet).to_vec();
        let index = charts.iter().position(|own| own.id == id);
        let index = index.ok_or(EditError::Rule(UNKNOWN))?;
        let own = &mut charts[index];
        let anchor = match edit {
            ChartEdit::Place(anchor) => Some(*anchor),
            ChartEdit::Move(cell) => Some(moved(own.anchor, *cell)),
            ChartEdit::Size(width, height) => Some(resized(own.anchor, *width, *height)),
            ChartEdit::Look(change) => {
                own.chart = own.chart.changed(change).map_err(EditError::Rule)?;
                if own.pivot.is_some() {
                    check_kind(own.chart.kind)?;
                }
                None
            }
            ChartEdit::Data { sheet, range, .. }
                if let Some(pivot) = self
                    .pivot_at(CellKey::new(*sheet, range.start))
                    .filter(|own| own.source != crate::PivotSource::Model) =>
            {
                self.plot_pivot(&mut own.chart, *sheet, pivot)?;
                own.pivot = Some(pivot.id);
                None
            }
            ChartEdit::Data { sheet, range, by } => {
                own.pivot = None;
                let known = std::mem::take(&mut own.chart.series);
                let mut series = self.chart_series(*sheet, *range, *by, own.chart.kind)?;
                for (new, old) in series.iter_mut().zip(known) {
                    // Номер цвета в исходном файле не обязан совпадать с порядком ряда.
                    new.accent = old.accent;
                    new.color = old.color;
                    new.colors = old.colors;
                    new.labels = old.labels;
                    new.trace = old.trace;
                    new.overlay = old.overlay;
                    new.is_secondary = old.is_secondary;
                    new.origin = old.origin;
                }
                own.chart.is_percent = self.is_share(*sheet, &series);
                own.chart.series = series;
                own.chart.check().map_err(EditError::Rule)?;
                own.chart.fix_colors();
                None
            }
            ChartEdit::Rename(name) => {
                own.name.clone_from(name);
                None
            }
            ChartEdit::Remove => {
                charts.remove(index);
                None
            }
        };
        if let Some(anchor) = anchor {
            let anchor = check_anchor(anchor)?;
            let own = &mut charts[index];
            if own.anchor != anchor {
                own.anchor = anchor;
                if matches!(anchor, ChartAnchor::Sized { .. }) {
                    own.placement = Placement::Move;
                }
            }
        }
        let label = match edit {
            ChartEdit::Place(_) | ChartEdit::Move(_) => {
                Phrase::new("Место диаграммы", "Move chart")
            }
            ChartEdit::Size(..) => Phrase::new("Размер диаграммы", "Resize chart"),
            ChartEdit::Look(_) | ChartEdit::Rename(_) => {
                Phrase::new("Вид диаграммы", "Change chart")
            }
            ChartEdit::Data { .. } => Phrase::new("Данные диаграммы", "Chart data"),
            ChartEdit::Remove => Phrase::new("Удаление диаграммы", "Delete chart"),
        };
        let mut operations = Vec::new();
        if charts != self.charts_on(sheet) {
            operations.push(Operation::SetCharts { sheet, charts });
        }
        Ok(SheetsTransaction::new(label, operations))
    }

    pub(crate) fn apply_charts(
        &mut self,
        sheet: SheetId,
        charts: &[ChartObject],
    ) -> Result<Operation, EditError> {
        self.check_rules_lock(sheet)?;
        let known = &mut self.sheet_layout(sheet)?.charts;
        Ok(Operation::SetCharts {
            sheet,
            charts: std::mem::replace(known, charts.to_vec()),
        })
    }
}
