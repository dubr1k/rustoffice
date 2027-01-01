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
