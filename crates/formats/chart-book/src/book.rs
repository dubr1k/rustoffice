//! Вложенная книга: запись таблицы и ряды, построенные по её ячейкам.

use std::sync::Arc;

use ro_calc::{Cell, CellKey, Environment, Range, SheetId, Value};
use ro_charts::{Chart, DataCell};
use ro_codecs::Limits;
use ro_i18n::Phrase;
use ro_sheets::{
    ChartAnchor, ChartEdit, ChartId, ChartObject, Content, Corner, Operation, Placement, SeriesIn,
    SheetsSession, SheetsTransaction, Workbook,
};
use ro_xlsx::XlsxFile;

use crate::ChartBookError;

const LABEL: Phrase = Phrase::new("Данные диаграммы", "Chart data");

type Written = (Chart, Arc<[u8]>);

/// Новая книга с одной таблицей.
pub(crate) fn fresh(
    table: &[Vec<DataCell>],
    by: Option<SeriesIn>,
    chart: &Chart,
) -> Result<Written, ChartBookError> {
    let (file, book) = XlsxFile::blank(Environment::default())?;
    let sheet = book.first_sheet().ok_or(ChartBookError::Broken)?;
    let place = Place {
        sheet,
        start: Cell::default(),
        is_turned: false,
    };
    let mut session = SheetsSession::new(book);
    let empty: &[Vec<DataCell>] = &[];
    place.write(&mut session, empty, table)?;
    let by = by.unwrap_or(SeriesIn::Columns);
    finish(&file, session, (place, table), by, chart)
}

/// Меняет ячейки прежней книги. Формулы и оформление остальных остаются.
/// `known` показывает, где данные лежат сейчас, `chart` — вид после правки.
pub(crate) fn change(
    bytes: Arc<[u8]>,
    (known, chart): (&Chart, &Chart),
    table: &[Vec<DataCell>],
    by: Option<SeriesIn>,
) -> Result<Written, ChartBookError> {
    let (file, book) = XlsxFile::open(bytes, Limits::default(), Environment::default())?;
    let home = book.first_sheet().ok_or(ChartBookError::Broken)?;
    crate::verify::matches_book(known, &book)?;
    let object = object(known.clone());
    let mut session = SheetsSession::new(book);
    // Место данных ищется по ссылкам рядов, для этого нужна диаграмма на листе.
    let mut probe = session.clone();
    probe.commit(placed(home, object.clone()))?;
    let found = probe.model().chart_range(&object);
    let (sheet, range, was) = found.ok_or(ChartBookError::Scattered)?;
    let place = Place {
        sheet,
        start: range.start,
        is_turned: was == SeriesIn::Rows,
    };
    let old = known.table();
    let is_whole = place.range(size(&old)) == range;
    if !is_whole {
        return Err(ChartBookError::Scattered);
    }
    place.write(&mut session, &old, table)?;
    // На листе перевёрнутой таблицы строки и столбцы меняются местами.
    let by = match (by, place.is_turned) {
        (None | Some(SeriesIn::Columns), turned) => match turned {
            true => SeriesIn::Rows,
            false => SeriesIn::Columns,
        },
        (Some(SeriesIn::Rows), true) => SeriesIn::Columns,
        (Some(SeriesIn::Rows), false) => SeriesIn::Rows,
    };
    finish(&file, session, (place, table), by, chart)
}

fn size(table: &[Vec<DataCell>]) -> (u32, u32) {
    let columns = table.iter().map(Vec::len).max().unwrap_or(0);
    (table.len().max(1) as u32, columns.max(1) as u32)
}

/// Положение таблицы на листе. У перевёрнутой ряды идут строками.
#[derive(Clone, Copy)]
struct Place {
    sheet: SheetId,
    start: Cell,
    is_turned: bool,
}

impl Place {
    fn cell(self, row: u32, column: u32) -> Cell {
        let (row, column) = match self.is_turned {
            true => (column, row),
            false => (row, column),
        };
        Cell::new(
            self.start.row.saturating_add(row),
            self.start.column.saturating_add(column),
        )
    }

    fn range(self, (rows, columns): (u32, u32)) -> Range {
        Range::new(self.start, self.cell(rows - 1, columns - 1))
    }

    /// Записывает отличия `new` от `old`.
    fn write(
        self,
        session: &mut SheetsSession,
        old: &[Vec<DataCell>],
        new: &[Vec<DataCell>],
    ) -> Result<(), ChartBookError> {
        let ((old_rows, old_columns), (rows, columns)) = (size(old), size(new));
        let blank = DataCell::Blank;
        let at = |table: &[Vec<DataCell>], row: u32, column: u32| {
            let line = table.get(row as usize);
            let cell = line.and_then(|line| line.get(column as usize));
            cell.unwrap_or(&blank).clone()
        };
        let is_fresh = old.is_empty();
        let mut operations = Vec::new();
        for row in 0..rows.max(old_rows) {
            for column in 0..columns.max(old_columns) {
                let is_known = !is_fresh && row < old_rows && column < old_columns;
                let (before, after) = (at(old, row, column), at(new, row, column));
                let key = CellKey::new(self.sheet, self.cell(row, column));
                if !is_known
                    && !is_fresh
                    && (session.model().book.formula(key).is_some()
                        || !session.model().book.value(key).is_blank())
                {
                    return Err(ChartBookError::Occupied);
                }
                if before == after {
                    continue;
                }
                operations.push(Operation::SetCell {
                    key,
                    content: Content::Value(match after {
                        DataCell::Blank => Value::Blank,
                        DataCell::Number(number) => Value::Number(number),
                        DataCell::Text(text) => Value::Text(text.as_str().into()),
                    }),
                });
            }
        }
        if !operations.is_empty() {
            session.commit(SheetsTransaction::new(LABEL, operations))?;
        }
        Ok(())
    }
}

fn object(chart: Chart) -> ChartObject {
    ChartObject {
        id: ChartId(u32::MAX),
        name: String::new(),
        anchor: ChartAnchor::Sized {
            from: Corner::default(),
            width: 100.0,
            height: 100.0,
        },
        placement: Placement::Move,
        chart,
        origin: None,
        pivot: None,
        place: None,
    }
}

fn placed(sheet: SheetId, own: ChartObject) -> SheetsTransaction {
    let charts = vec![own];
    SheetsTransaction::single(LABEL, Operation::SetCharts { sheet, charts })
}

/// Записывает книгу и строит ряды: диаграмма стоит на листе только для этого
/// и в книгу не попадает.
fn finish(
    file: &XlsxFile,
    mut session: SheetsSession,
    (place, table): (Place, &[Vec<DataCell>]),
    by: SeriesIn,
    chart: &Chart,
) -> Result<Written, ChartBookError> {
    let bytes = file.write(session.model())?;
    let own = object(chart.clone());
    let id = own.id;
    session.commit(placed(place.sheet, own))?;
    let edit = ChartEdit::Data {
        sheet: place.sheet,
        range: place.range(size(table)),
        by: Some(by),
    };
    let edit = session.model().edit_chart(id, &edit)?;
    session.commit(edit)?;
    let found = Workbook::chart(session.model(), id);
    let chart = found.ok_or(ChartBookError::Broken)?.chart.clone();
    Ok((chart, bytes.into()))
}
