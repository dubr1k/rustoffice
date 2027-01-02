//! Сравнение записанной книги с книгой в памяти.

use std::collections::BTreeSet;

use ro_calc::{CellKey, SheetId};
use ro_i18n::Language;
use ro_sheets::{SheetLayout, SheetVisibility, Workbook};

use super::cell::file_value;
use crate::XlsxError;

pub(crate) fn verify(expected: &Workbook, actual: &Workbook) -> Result<(), XlsxError> {
    let different = |address: String| Err(XlsxError::Verification { address });
    if expected.book.settings.date_1904 != actual.book.settings.date_1904 {
        return different("workbookPr.date1904".into());
    }
    if expected.book.settings != actual.book.settings {
        return different("calcPr".into());
    }
    if !crate::external::update::is_written(expected.book.links(), actual.book.links()) {
        return different("externalLinks".into());
    }
    if expected.properties != actual.properties {
        return different("docProps".into());
    }
    let (wanted, written) = (&expected.sources, &actual.sources);
    if wanted.queries != written.queries {
        return different("Power Query".to_owned());
    }
    if wanted.definition != written.definition || wanted.loads != written.loads {
        return different("Data model".to_owned());
    }
    if !ro_macros::says_same(expected.macros.as_ref(), actual.macros.as_ref()) {
        return different("vbaProject".into());
    }
    let look = |format: &ro_sheets::CellFormat| ro_sheets::CellFormat {
        origin: None,
        ..format.clone()
    };
    let formats = || expected.formats.iter().zip(&actual.formats);
    if expected.formats.len() != actual.formats.len()
        || formats().any(|(known, written)| look(known) != look(written))
    {
        return different("styles".into());
    }
    let names = |workbook: &Workbook| -> BTreeSet<String> {
        let names = workbook.book.names().iter();
        names
            .map(|name| {
                format!(
                    "{} {:?} {}",
                    name.name.to_lowercase(),
                    name.scope,
                    name.source
                )
            })
            .collect()
    };
    if names(expected) != names(actual) {
        return different("definedNames".into());
    }
    let tables = expected.book.tables();
    let is_kept = |name: &String| match (expected.table(name), actual.table(name)) {
        (Some(known), Some(written)) => super::tables::looks_same(&known, &written),
        _ => false,
    };
    if tables.len() != actual.book.tables().len()
        || !tables.iter().map(|table| &table.name).all(is_kept)
    {
        return different("tables".into());
    }
    let order = |workbook: &Workbook| -> Vec<(SheetId, SheetVisibility)> {
        let layouts = workbook.layouts.iter();
        layouts
            .map(|layout| (layout.id, layout.visibility))
            .collect()
    };
    if order(expected) != order(actual) {
        return different("sheets".into());
    }
    if expected.protection != actual.protection {
        return different("workbookProtection".into());
    }
    for (layout, other) in expected.layouts.iter().zip(&actual.layouts) {
        if layout.protection != other.protection {
            let name = sheet_name(expected, layout.id);
            return different(format!("{name}!sheetProtection"));
        }
        if !crate::scenarios::looks_same(&layout.scenarios, &other.scenarios) {
            return different(format!("{}!scenarios", sheet_name(expected, layout.id)));
        }
        for cell in super::sheet::occupied(&[(expected, layout), (actual, other)]) {
            let key = CellKey::new(layout.id, cell);
            if !same(expected, actual, key, CellKey::new(other.id, cell)) {
                return different(expected.address(key));
            }
        }
        if !same_widths(layout, other) || !same_hidden(layout, other) {
            return different(format!("{}!cols", sheet_name(expected, layout.id)));
        }
        if sheet_name(expected, layout.id) != sheet_name(actual, other.id) {
            return different(sheet_name(expected, layout.id));
        }
        let merged = |layout: &SheetLayout| layout.merged.iter().copied().collect::<BTreeSet<_>>();
        if merged(layout) != merged(other) || layout.frozen != other.frozen {
            return different(format!("{}!sheetViews", sheet_name(expected, layout.id)));
        }
        fn hidden(data: &ro_calc::SheetData) -> (&BTreeSet<u32>, &BTreeSet<u32>) {
            (&data.hidden_rows, &data.filtered_rows)
        }
        if layout.filter != other.filter
            || expected.book.sheet(layout.id).map(hidden) != actual.book.sheet(other.id).map(hidden)
        {
            return different(format!("{}!autoFilter", sheet_name(expected, layout.id)));
        }
        if layout.print != other.print {
            return different(format!("{}!pageSetup", sheet_name(expected, layout.id)));
        }
        if layout.rules != other.rules {
            let name = sheet_name(expected, layout.id);
            return different(format!("{name}!conditionalFormatting"));
        }
        if !same_validations(layout, other) {
            let name = sheet_name(expected, layout.id);
            return different(format!("{name}!dataValidations"));
        }
        let has = |link: &ro_sheets::Hyperlink| other.links.contains(link);
        if layout.links.len() != other.links.len()
            || layout.links != other.links && !layout.links.iter().all(has)
        {
            let name = sheet_name(expected, layout.id);
            return different(format!("{name}!hyperlinks"));
        }
        if !super::comments::is_same(&layout.comments, &other.comments) {
            let name = sheet_name(expected, layout.id);
            return different(format!("{name}!comments"));
        }
        let is_same = |is_model: bool| {
            let own = |layout: &'_ SheetLayout| -> Vec<ro_sheets::PivotTable> {
                let own = layout.pivots.iter();
                own.filter(|own| (own.source == ro_sheets::PivotSource::Model) == is_model)
                    .cloned()
                    .collect()
            };
            let (known, written) = (own(layout), own(other));
            let mut pairs = known.iter().zip(&written);
            known.len() == written.len() && pairs.all(|(a, b)| super::pivots::looks_same(a, b))
        };
        if !is_same(false) || !is_same(true) {
            let name = sheet_name(expected, layout.id);
            return different(format!("{name}!pivotTables"));
        }
        let mut pairs = layout.pictures.iter().zip(&other.pictures);
        if layout.pictures.len() != other.pictures.len()
            || !pairs.all(|(a, b)| super::pictures::looks_same(a, b))
        {
            let name = sheet_name(expected, layout.id);
            return different(format!("{name}!drawing"));
        }
        let mut pairs = layout.figures.iter().zip(&other.figures);
        if layout.figures.len() != other.figures.len()
            || !pairs.all(|(a, b)| super::figures::looks_same(a, b))
        {
            return different(format!("{}!shapes", sheet_name(expected, layout.id)));
        }
        let mut pairs = layout.slicers.iter().zip(&other.slicers);
        if layout.slicers.len() != other.slicers.len()
            || !pairs.all(|(a, b)| super::slicers::looks_same(a, b))
        {
            return different(format!("{}!slicers", sheet_name(expected, layout.id)));
        }
        let mut pairs = layout.charts.iter().zip(&other.charts);
        if layout.charts.len() != other.charts.len()
            || sources(layout) != sources(other)
            || !pairs.all(|(a, b)| super::charts::looks_same(a, b))
        {
            return different(format!("{}!charts", sheet_name(expected, layout.id)));
        }
    }
    Ok(())
}

/// Запись до края листа читается не до конца, и после её деления дальние
/// столбцы получают ширину, которой в памяти нет. Различие значений важно везде.
fn same_widths(layout: &SheetLayout, other: &SheetLayout) -> bool {
    const NEAR: u32 = 256;
    let columns: BTreeSet<u32> = layout
        .widths
        .keys()
        .chain(other.widths.keys())
        .copied()
        .collect();
    columns.into_iter().all(|column| {
        match (layout.widths.get(&column), other.widths.get(&column)) {
            (Some(a), Some(b)) => (a - b).abs() < 1.0,
            _ => column >= NEAR,
        }
    })
}

/// Области правил не пересекаются, поэтому порядок не важен: запись из
/// расширения листа читается последней.
fn same_validations(layout: &SheetLayout, other: &SheetLayout) -> bool {
    let (expected, actual) = (&layout.validations, &other.validations);
    let has = |own: &ro_sheets::Validation| actual.contains(own);
    expected.len() == actual.len() && (expected == actual || expected.iter().all(has))
}

/// После удаления столбцов скрытый хвост листа остаётся скрытым до края.
fn same_hidden(layout: &SheetLayout, other: &SheetLayout) -> bool {
    let (expected, actual) = (&layout.hidden_columns, &other.hidden_columns);
    if !expected.is_subset(actual) {
        return false;
    }
    let extra: Vec<u32> = actual.difference(expected).copied().collect();
    let Some(first) = extra.first() else {
        return true;
    };
    let is_tail = extra.len() as u32 == ro_calc::MAX_COLUMNS - first;
    is_tail
        && first
            .checked_sub(1)
            .is_some_and(|last| expected.contains(&last))
}

/// Откуда берут данные диаграммы листа.
fn sources(layout: &SheetLayout) -> Vec<Option<&str>> {
    let series = layout.charts.iter().flat_map(|known| &known.chart.series);
    series
        .flat_map(|series| [&series.values.formula, &series.categories.formula])
        .map(Option::as_deref)
        .collect()
}

fn sheet_name(workbook: &Workbook, sheet: SheetId) -> String {
    let data = workbook.book.sheet(sheet);
    data.map(|sheet| sheet.name.clone()).unwrap_or_default()
}

/// Чтения и поля введённых значений не должны пропасть. Поля, которые дала
/// формула, в файл не попадают: Excel вычислит их сам.
fn same_notes(expected: &Workbook, actual: &Workbook, a: CellKey, b: CellKey) -> bool {
    if expected.book.formula(a).is_some() {
        return true;
    }
    let origin = |workbook: &Workbook, key| {
        let rich = workbook.book.rich(key);
        rich.and_then(|rich| rich.origin())
    };
    expected.book.reading(a) == actual.book.reading(b) && origin(expected, a) == origin(actual, b)
}

fn same(expected: &Workbook, actual: &Workbook, a: CellKey, b: CellKey) -> bool {
    let text = |workbook: &Workbook, key| workbook.book.formula_text(key, Language::English);
    file_value(&expected.book.value(a)) == file_value(&actual.book.value(b))
        && text(expected, a) == text(actual, b)
        && same_notes(expected, actual, a, b)
        && expected.style(a) == actual.style(b)
}
