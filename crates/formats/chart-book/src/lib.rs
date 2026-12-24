//! Диаграмма слайда и документа. Её числа хранит вложенная книга Excel, а
//! вид — отдельная запись. Правка меняет обе согласованно, поэтому после неё
//! данные можно открыть в Office.

mod book;
mod error;
mod verify;

use std::sync::Arc;

use ro_charts::{Chart, ChartChange, ChartKind, ChartSource, DataCell, Side};
use ro_codecs::Limits;
use ro_drawing::{Palette, chart};
use ro_shapes::Theme;

pub use error::ChartBookError;

/// Идентификатор отношения к вложенной книге в новой диаграмме.
const BOOK: &str = "rId1";
/// Строк и столбцов в таблице данных.
pub const MAX_ROWS: usize = 1000;
pub const MAX_COLUMNS: usize = 256;

pub type Embedded = (Chart, Arc<ChartSource>);

/// Где лежат ряды в переданной таблице.
pub use ro_sheets::SeriesIn;

/// Новая диаграмма по таблице с заголовками. Без `by` ряды идут столбцами.
/// `size` — кегль надписей в сотых
/// долях пункта.
pub fn create(
    table: &[Vec<DataCell>],
    by: Option<SeriesIn>,
    change: &ChartChange,
    theme: &Theme,
    size: u32,
) -> Result<Embedded, ChartBookError> {
    check(table)?;
    let kind = change.kind.unwrap_or_default();
    let plain = Chart {
        kind,
        varies: kind == ChartKind::Pie,
        accents: theme.colors[4..10].to_vec(),
        ..Chart::default()
    };
    let (mut chart, workbook) = book::fresh(table, by, &plain)?;
    if chart.series.len() > 1 || kind == ChartKind::Pie {
        chart.legend = Some(Side::Bottom);
    }
    let mut chart = chart.changed(change).map_err(ChartBookError::Chart)?;
    chart.fix_colors();
    let content = chart::create(&chart, Some(size), Some(BOOK)).into_bytes();
    let shown = chart::parse(&content, &Palette::of(theme), &Limits::default())
        .ok_or(ChartBookError::Broken)?;
    verify::written(&chart, &shown, workbook.clone())?;
    let source = ChartSource {
        content: content.into(),
        workbook: Some((BOOK.to_owned(), workbook)),
        style: None,
        colors: None,
    };
    Ok((shown, Arc::new(source)))
}

/// Запись готовой диаграммы из другого формата: вид остаётся её собственным,
/// данные ложатся в новую вложенную книгу.
pub fn embed(chart: &Chart, theme: &Theme, size: u32) -> Result<Embedded, ChartBookError> {
    let table = chart.table();
    check(&table)?;
    let (mut chart, workbook) = book::fresh(&table, Some(SeriesIn::Columns), chart)?;
    chart.fix_colors();
    let content = chart::create(&chart, Some(size), Some(BOOK)).into_bytes();
    let shown = chart::parse(&content, &Palette::of(theme), &Limits::default())
        .ok_or(ChartBookError::Broken)?;
    verify::written(&chart, &shown, workbook.clone())?;
    let source = ChartSource {
        content: content.into(),
        workbook: Some((BOOK.to_owned(), workbook)),
        style: None,
        colors: None,
    };
    Ok((shown, Arc::new(source)))
}

/// Правка диаграммы. `table` — новая таблица данных целиком.
pub fn edit(
    (known, source): (&Chart, &ChartSource),
    change: &ChartChange,
    table: Option<(&[Vec<DataCell>], Option<SeriesIn>)>,
    theme: &Theme,
) -> Result<Embedded, ChartBookError> {
    let limits = Limits::default();
    let mut chart = known.changed(change).map_err(ChartBookError::Chart)?;
    let mut source = source.clone();
    let mut content = source.content.to_vec();
    if let Some((table, by)) = table {
        check(table)?;
        let workbook = match &source.workbook {
            Some((id, bytes)) => {
                let (new, bytes) = book::change(bytes.clone(), (known, &chart), table, by)?;
                chart = new;
                (id.clone(), bytes)
            }
            None => {
                let (new, bytes) = book::fresh(table, by, &chart)?;
                chart = new;
                // В импортированной диаграмме rId1 может вести к отдельной палитре.
                let id = [BOOK, "rId2", "rId3"]
                    .into_iter()
                    .find(|id| {
                        [&source.style, &source.colors]
                            .into_iter()
                            .flatten()
                            .all(|part| part.id != *id)
                    })
                    .ok_or(ChartBookError::Broken)?;
                content = chart::link_book(&content, id, &limits).map_err(ChartBookError::Chart)?;
                (id.to_owned(), bytes)
            }
        };
        source.workbook = Some(workbook);
    }
    let palette = Palette::of(theme);
    // Значения по умолчанию из отдельных частей не превращаем
    // при редактировании в явные свойства самой диаграммы.
    if source.style.is_some() || source.colors.is_some() {
        let plain = chart::parse(&content, &palette, &limits).ok_or(ChartBookError::Broken)?;
        chart.background = plain.background;
        chart.field = plain.field;
        chart.ink = plain.ink;
        if change.scheme.is_none() {
            chart.scheme = plain.scheme;
        }
    }
    let content =
        chart::update(&content, &palette, &chart, &limits).map_err(ChartBookError::Chart)?;
    // Показ берётся из записи: так окно видит то же, что увидит Office.
    let mut shown = chart::parse(&content, &palette, &limits).ok_or(ChartBookError::Broken)?;
    chart::apply_appearance(&mut shown, &source, &palette, &limits);
    if table.is_some() {
        let (_, bytes) = source.workbook.as_ref().ok_or(ChartBookError::Broken)?;
        verify::written(&chart, &shown, bytes.clone())?;
    }
    source.content = content.into();
    Ok((shown, Arc::new(source)))
}

fn check(table: &[Vec<DataCell>]) -> Result<(), ChartBookError> {
    let columns = table.iter().map(Vec::len).max().unwrap_or(0);
    let is_finite = |cell: &DataCell| !matches!(cell, DataCell::Number(n) if !n.is_finite());
    match table.len() <= MAX_ROWS && columns <= MAX_COLUMNS && table.iter().flatten().all(is_finite)
    {
        true => Ok(()),
        false => Err(ChartBookError::TooLarge),
    }
}
