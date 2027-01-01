//! Диаграмма из Calc при изменении ячейки получает новые данные и сохраняет
//! обе заливки при переходе через рабочую книгу XLSX.

use ro_calc::{Cell, CellKey, Value};
use ro_codecs::Limits;
use ro_ledger::{Entry, Ledger, Sheet};
use ro_odf::OdfFile;
use ro_sheets::charts::{Chart, ChartKind, DataRange, Series};
use ro_sheets::{ChartAnchor, ChartId, ChartObject, Corner, Placement, SheetsSession};

const FIELD: [u8; 3] = [255; 3];
const BACKGROUND: [u8; 3] = [0x94, 0xc3, 0xe7];

fn sample() -> Ledger {
    let mut sheet = Sheet {
        name: "Data".to_owned(),
        ..Sheet::default()
    };
    sheet.cells.insert(
        Cell::default(),
        Entry {
            value: Value::Number(3.0),
            ..Entry::default()
        },
    );
    sheet.extras.charts.push(ChartObject {
        id: ChartId::default(),
        name: "Итоги".to_owned(),
        anchor: ChartAnchor::Sized {
            from: Corner::default(),
            width: 300.,
            height: 180.,
        },
        placement: Placement::Move,
        chart: Chart {
            kind: ChartKind::Column,
            field: Some(FIELD),
            background: Some(BACKGROUND),
            series: vec![Series {
                values: DataRange {
                    formula: Some("Data!$A$1".to_owned()),
                    points: vec![Some(3.)],
                },
                ..Series::default()
            }],
            ..Chart::default()
        },
        pivot: None,
        origin: None,
        place: None,
    });
    Ledger {
        sheets: vec![sheet],
        ..Ledger::default()
    }
}

fn roundtrip(ledger: &Ledger) -> Ledger {
    let limits = Limits::default();
    let (copy, notes) = ro_ods::write(ledger, &limits).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    let file = OdfFile::open(copy, limits).unwrap();
    let (again, notes) = ro_ods::read(&file).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    again
}

#[test]
fn edit_chart_source_without_changing_plot_or_background() {
    let limits = Limits::default();
    let source = roundtrip(&sample());
    let chart = &source.sheets[0].extras.charts[0].chart;
    assert_eq!(chart.field, Some(FIELD));
    assert_eq!(chart.background, Some(BACKGROUND));
    let (file, book) = ro_ledger::open(&source, &limits, Default::default()).unwrap();
    let key = CellKey::new(book.first_sheet().unwrap(), Cell::default());
    let mut session = SheetsSession::new(book);
    let edit = session.model().set_value(key, Value::Number(7.));
    session.commit(edit).unwrap();
    let copy = file.write(session.model()).unwrap();
    let edited = ro_ledger::read(copy, &limits, Default::default()).unwrap();
    let saved = roundtrip(&edited);
    for ledger in [&edited, &saved] {
        let again = &ledger.sheets[0].extras.charts[0].chart;
        assert_eq!(again.field, chart.field);
        assert_eq!(again.background, chart.background);
        assert_eq!(
            again.series[0].values.formula,
            chart.series[0].values.formula
        );
        assert_eq!(
            ledger.sheets[0].cells[&Cell::default()].value,
            Value::Number(7.)
        );
    }
    let (_, reopened) = ro_ledger::open(&saved, &limits, Default::default()).unwrap();
    let charts = reopened.charts_on(reopened.first_sheet().unwrap());
    assert_eq!(charts[0].chart.series[0].values.points, vec![Some(7.)]);
}

/// Calc выбирает один источник для всей диаграммы. Если ссылка на книгу
/// пропала, даже при верных адресах используется только сохранённая копия.
fn chart_source(ledger: &Ledger, warns: bool) -> Option<String> {
    let limits = Limits::default();
    let (copy, notes) = ro_ods::write(ledger, &limits).unwrap();
    assert_eq!(!notes.is_empty(), warns, "{notes:?}");
    let file = OdfFile::open(copy, limits).unwrap();
    let part = &file.content;
    let object = part
        .descendants(part.root())
        .find(|node| part.is(*node, "draw:object"))
        .unwrap();
    let path = part.attribute(object, "xlink:href").unwrap();
    let (chart, _) = file.object(&path).unwrap();
    let root = chart
        .descendants(chart.root())
        .find(|node| chart.is(*node, "chart:chart"))
        .unwrap();
    chart.attribute(root, "xlink:href")
}

#[test]
fn calc_follows_the_sheet_only_for_linked_charts() {
    let mut ledger = sample();
    assert_eq!(chart_source(&ledger, false).as_deref(), Some(".."));
    ledger.sheets[0].extras.charts[0].chart.series[0]
        .values
        .formula = None;
    assert!(chart_source(&ledger, false).is_none());
}

#[test]
fn mixed_series_keep_local_categories_with_a_warning() {
    let mut ledger = sample();
    ledger.sheets[0].extras.charts[0].chart.series[0]
        .categories
        .points = vec!["Март".to_owned()];
    assert!(chart_source(&ledger, true).is_none());
    let limits = Limits::default();
    let (copy, _) = ro_ods::write(&ledger, &limits).unwrap();
    let file = OdfFile::open(copy, limits).unwrap();
    let (again, _) = ro_ods::read(&file).unwrap();
    let series = &again.sheets[0].extras.charts[0].chart.series[0];
    assert_eq!(series.values.formula.as_deref(), Some("Data!$A$1"));
    assert_eq!(series.categories.points, ["Март"]);
}

#[test]
fn sheet_name_containing_local_table_stays_linked() {
    let mut ledger = sample();
    ledger.sheets[0].name = "my-local-table".to_owned();
    let formula = "'my-local-table'!$A$1";
    ledger.sheets[0].extras.charts[0].chart.series[0]
        .values
        .formula = Some(formula.to_owned());
    let saved = roundtrip(&ledger);
    assert_eq!(
        saved.sheets[0].extras.charts[0].chart.series[0]
            .values
            .formula
            .as_deref(),
        Some(formula)
    );
}
