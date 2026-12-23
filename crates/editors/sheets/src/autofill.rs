//! Заполнение листа рядом: выбирает строки или столбцы, читает образец и пишет
//! продолжение вместе с оформлением.

use ro_calc::{Cell, CellKey, Range, SheetId, Value, datetime};
use ro_i18n::Phrase;

use crate::commands::limit;
use crate::series::{Lane, Next, Seed, SeriesKind};
use crate::{Content, EditError, Operation, Selection, SheetsTransaction, Workbook};

const SERIES: Phrase = Phrase::new("Заполнение ряда", "Fill series");

/// Ячейки по направлению ряда и поперёк него.
#[derive(Clone, Copy)]
enum Axis {
    Down,
    Across,
}

impl Axis {
    fn along(self, range: Range) -> (u32, u32) {
        match self {
            Self::Down => (range.start.row, range.end.row),
            Self::Across => (range.start.column, range.end.column),
        }
    }

    fn lanes(self, range: Range) -> (u32, u32) {
        match self {
            Self::Down => (range.start.column, range.end.column),
            Self::Across => (range.start.row, range.end.row),
        }
    }

    fn cell(self, place: u32, lane: u32) -> Cell {
        match self {
            Self::Down => Cell::new(place, lane),
            Self::Across => Cell::new(lane, place),
        }
    }
}

impl Workbook {
    /// Продолжает образец `source` на весь диапазон `target`, который расширяет
    /// его в одну сторону. Строки, скрытые фильтром, не меняются.
    pub fn extend(
        &self,
        sheet: SheetId,
        source: Range,
        target: Range,
        kind: SeriesKind,
    ) -> Result<SheetsTransaction, EditError> {
        limit(target)?;
        let axis = direction(source, target).ok_or_else(|| {
            EditError::Series(Phrase::new(
                "диапазон должен продолжать образец вниз, вверх, вправо или влево",
                "the range must extend the sample down, up, right or left",
            ))
        })?;
        let data = self.book.sheet(sheet);
        let is_shown = |place: &u32| match axis {
            Axis::Down => data.is_none_or(|data| !data.filtered_rows.contains(place)),
            Axis::Across => true,
        };
        let (from, to) = axis.along(target);
        let places: Vec<u32> = (from..=to).filter(is_shown).collect();
        let (low, high) = axis.along(source);
        let sample = places.partition_point(|place| *place < low)
            ..places.partition_point(|place| *place <= high);
        if sample.is_empty() {
            return Err(nothing());
        }
        let epoch = match self.book.settings.date_1904 {
            true => datetime::OFFSET_1904,
            false => 0.0,
        };
        let styles = self.layout(sheet).map(|layout| &layout.styles);
        let mut operations = Vec::new();
        let (mut is_moving, mut has_formula) = (false, false);
        let (first, last) = axis.lanes(target);
        for lane in first..=last {
            let origin =
                |index: usize| CellKey::new(sheet, axis.cell(places[sample.start + index], lane));
            let seeds: Vec<Seed> = (0..sample.len())
                .map(|index| self.seed(origin(index)))
                .collect();
            let series = Lane::new(&seeds, kind, epoch)?;
            is_moving |= series.is_moving();
            for (index, place) in places.iter().enumerate() {
                if sample.contains(&index) {
                    continue;
                }
                let key = CellKey::new(sheet, axis.cell(*place, lane));
                let order = index as i64 - sample.start as i64;
                let from = origin(order.rem_euclid(sample.len() as i64) as usize);
                let source = self.book.view(from);
                has_formula |= source.formula.is_some();
                let content = match series.at(order)? {
                    Next::Value(value) => Content::Value(value),
                    Next::Copy(_) => match self.book.formula_for(from, key.cell) {
                        Some(formula) => Content::Formula(formula),
                        None => Content::Value(source.value.clone()),
                    },
                };
                let style = styles.and_then(|styles| styles.get(&from.cell)).copied();
                operations.push(Operation::SetCell { key, content });
                operations.push(Operation::SetStyle { key, style });
            }
        }
        let is_plain = matches!(kind, SeriesKind::Auto | SeriesKind::Flip | SeriesKind::Copy);
        if !is_plain && !is_moving && !has_formula {
            return Err(EditError::Series(Phrase::new(
                "в образце нет значений для такого ряда",
                "the sample has no values for this kind of series",
            )));
        }
        Ok(SheetsTransaction::new(SERIES, operations))
    }

    /// Продолжает ряд внутри выделения. Образец — заполненные ячейки в его
    /// начале, направление — длинная сторона.
    pub fn series(
        &self,
        selection: &Selection,
        kind: SeriesKind,
    ) -> Result<SheetsTransaction, EditError> {
        let range = selection.range();
        limit(range)?;
        let source = self.sample(selection).ok_or_else(nothing)?;
        self.extend(selection.sheet, source, range, kind)
            .map(|transaction| transaction.select(*selection))
    }

    /// Начало ряда в выделении. `None` — оно пустое или заполнено целиком.
    pub fn sample(&self, selection: &Selection) -> Option<Range> {
        let range = selection.range();
        limit(range).ok()?;
        let axis = match range.rows() >= range.columns() {
            true => Axis::Down,
            false => Axis::Across,
        };
        let ((from, to), (first, last)) = (axis.along(range), axis.lanes(range));
        let is_filled = |place: &u32| {
            let mut lanes = first..=last;
            lanes.any(|lane| !self.is_blank(selection.sheet, axis.cell(*place, lane)))
        };
        let count = (from..=to).take_while(is_filled).count() as u32;
        let is_partial = count > 0 && from + count <= to;
        is_partial.then(|| Range::new(range.start, axis.cell(from + count - 1, last)))
    }

    /// До какой строки продолжить образец по двойному щелчку на маркере: туда,
    /// где кончаются данные в столбце слева, а без них — справа.
    pub fn fill_down_range(&self, selection: &Selection) -> Option<Range> {
        let range = selection.range();
        let next = range.end.row.checked_add(1)?;
        let sides = [
            range.start.column.checked_sub(1),
            range.end.column.checked_add(1),
        ];
        let is_filled =
            |row: u32, column: u32| !self.is_blank(selection.sheet, Cell::new(row, column));
        let column = sides
            .into_iter()
            .flatten()
            .filter(|column| *column < ro_calc::MAX_COLUMNS)
            .find(|column| is_filled(next, *column))?;
        let count = (next..ro_calc::MAX_ROWS)
            .take_while(|row| is_filled(*row, column))
            .count() as u32;
        // Занятые ячейки под образцом не затираются: заполняется место до них.
        let is_free = |row: &u32| {
            let mut columns = range.start.column..=range.end.column;
            columns.all(|column| !is_filled(*row, column))
        };
        let free = (next..next + count).take_while(is_free).count() as u32;
        (free > 0).then(|| {
            let end = Cell::new(range.end.row + free, range.end.column);
            Range::new(range.start, end)
        })
    }

    fn is_blank(&self, sheet: SheetId, cell: Cell) -> bool {
        let view = self.book.view(CellKey::new(sheet, cell));
        view.formula.is_none() && view.value.is_blank()
    }

    fn seed(&self, key: CellKey) -> Seed {
        let view = self.book.view(key);
        match &view.value {
            _ if view.formula.is_some() => Seed::Other,
            Value::Number(number) => match self.format(key).number.is_date() {
                true => Seed::Date(*number),
                false => Seed::Number(*number),
            },
            Value::Text(text) => Seed::Text(text.to_string()),
            _ => Seed::Other,
        }
    }
}

fn nothing() -> EditError {
    EditError::Series(Phrase::new(
        "выделите начало ряда вместе с пустыми ячейками, которые нужно заполнить",
        "select the start of the series together with the empty cells to fill",
    ))
}

/// Ось, вдоль которой `target` продолжает `source` в одну сторону.
fn direction(source: Range, target: Range) -> Option<Axis> {
    [Axis::Down, Axis::Across].into_iter().find(|axis| {
        let (source_from, source_to) = axis.along(source);
        let (from, to) = axis.along(target);
        axis.lanes(source) == axis.lanes(target)
            && ((from == source_from && to > source_to) || (to == source_to && from < source_from))
    })
}
