//! Первая содержательная правка: количество меняет итог и точку диаграммы.

use std::sync::Arc;

use ro_calc::{Cell, CellKey, Range, Value};
use ro_charts::{Chart, DataRange, Series};
use ro_i18n::Language;
use ro_sheets::{
    ChartAnchor, ChartId, ChartObject, Corner, HorizontalAlign, Placement, Selection,
    SheetsSession, Workbook,
};

fn workbook() -> Workbook {
    let mut workbook = Workbook::with_sheet("Итоги").expect("книга");
    workbook.book.environment.now = 46_375.5;
    let sheet = workbook.first_sheet().expect("лист");
    let key = |address: &str| CellKey::new(sheet, Cell::parse(address).unwrap());
    workbook
        .book
        .set_value(key("A1"), Value::Number(3.0))
        .unwrap();
    workbook
        .book
        .set_value(key("B1"), Value::Number(12.5))
        .unwrap();
    workbook.book.enter_formula(key("C1"), "=A1*B1").unwrap();
    workbook.book.enter_formula(key("E1"), "=B1+1").unwrap();
    workbook.book.recalculate();
    workbook.layouts[0].charts.push(ChartObject {
        id: ChartId(1),
        name: "Итог".into(),
        anchor: ChartAnchor::Sized {
            from: Corner::default(),
            width: 300.0,
            height: 200.0,
        },
        placement: Placement::Move,
        chart: Chart {
            series: vec![Series {
                values: DataRange {
                    formula: Some("Итоги!$C$1".into()),
                    points: vec![Some(37.5)],
                },
                ..Series::default()
            }],
            ..Chart::default()
        },
        origin: Some(Arc::from("chart1")),
        pivot: None,
        place: None,
    });
    workbook
}

#[test]
fn chart_labels_match_the_russian_cell_on_mac() {
    let mut book = workbook();
    book.book.environment.language = Language::Russian;
    book.book.environment.platform = ro_calc::TextPlatform::Mac;
    let key = CellKey::new(book.first_sheet().unwrap(), Cell::parse("A1").unwrap());
    book.book.set_value(key, Value::Number(1234.5)).unwrap();
    book.formats[0].number = ro_sheets::NumberFormat::new("#,##0.00");
    book.layouts[0].charts[0].chart.series[0].categories.formula = Some("Итоги!$A$1".into());
    book.refresh_charts();
    let label = book.shown(key, Language::Russian).text;
    assert_eq!(label, "1 234,50");
    let categories = &book.layouts[0].charts[0].chart.series[0].categories;
    assert_eq!(categories.points, vec![label]);
    assert_eq!(book.shown(key, Language::English).text, "1,234.50");
}

fn point(session: &SheetsSession) -> Option<f64> {
    session.model().chart(ChartId(1)).unwrap().chart.series[0]
        .values
        .points[0]
}

#[test]
fn quantity_updates_total_and_chart() {
    let mut session = SheetsSession::new(workbook());
    let sheet = session.model().first_sheet().unwrap();
    let key = |address: &str| CellKey::new(sheet, Cell::parse(address).unwrap());
    let edit = session
        .model()
        .enter(key("A1"), "4", Language::Russian)
        .unwrap();
    session.commit(edit).unwrap();
    assert_eq!(session.model().book.value(key("C1")), Value::Number(50.0));
    assert_eq!(point(&session), Some(50.0));
    // Независимая формула E1 не пересчитывается.
    assert_eq!(session.model().last_calculation.evaluated, [key("C1")]);

    assert!(session.undo());
    assert_eq!(session.model().book.value(key("C1")), Value::Number(37.5));
    assert_eq!(point(&session), Some(37.5));
    assert!(session.redo());
    assert_eq!(point(&session), Some(50.0));
}

#[test]
fn typed_value_brings_its_format() {
    let mut session = SheetsSession::new(workbook());
    let sheet = session.model().first_sheet().unwrap();
    let key = |address: &str| CellKey::new(sheet, Cell::parse(address).unwrap());
    let enter = |session: &mut SheetsSession, address: &str, text: &str, language| {
        let edit = session.model().enter(key(address), text, language).unwrap();
        session.commit(edit).unwrap();
    };
    enter(&mut session, "A3", "19.12.2026", Language::Russian);
    enter(&mut session, "A4", "5%", Language::English);
    enter(
        &mut session,
        "A5",
        "=ЕСЛИ(A1>2;\"да\";\"нет\")",
        Language::Russian,
    );
    enter(&mut session, "A6", "'007", Language::Russian);
    let model = session.model();
    let shown = |address: &str, language| model.shown(key(address), language).text;
    assert_eq!(shown("A3", Language::Russian), "19.12.2026");
    assert_eq!(shown("A3", Language::English), "12/19/2026");
    assert_eq!(shown("A4", Language::Russian), "5%");
    assert_eq!(shown("A5", Language::English), "да");
    assert_eq!(
        model.shown(key("A5"), Language::English).align,
        HorizontalAlign::Left
    );
    assert_eq!(
        model.edit_text(key("A5"), Language::English),
        "=IF(A1>2,\"да\",\"нет\")"
    );
    assert_eq!(model.edit_text(key("A3"), Language::Russian), "19.12.2026");
    assert_eq!(model.edit_text(key("A4"), Language::Russian), "5%");
    assert_eq!(model.edit_text(key("A6"), Language::Russian), "'007");
    assert_eq!(model.edit_text(key("B1"), Language::Russian), "12,5");
    let formats = model.formats.len();
    // Повторный ввод даты использует уже добавленный формат.
    enter(&mut session, "B3", "20.12.2026", Language::Russian);
    assert_eq!(session.model().formats.len(), formats);
    for _ in 0..5 {
        assert!(session.undo());
    }
    assert_eq!(session.model().formats.len(), 1);
    assert_eq!(session.model().book.value(key("A3")), Value::Blank);
}

#[test]
fn fills_clears_and_restyles() {
    let mut session = SheetsSession::new(workbook());
    let sheet = session.model().first_sheet().unwrap();
    let key = |address: &str| CellKey::new(sheet, Cell::parse(address).unwrap());
    let range = Range::parse("C1:C3").unwrap();
    let selection = Selection {
        sheet,
        active: range.start,
        anchor: range.end,
    };
    for (address, text) in [("A2", "2"), ("B2", "10"), ("A3", "1"), ("B3", "7")] {
        let edit = session
            .model()
            .enter(key(address), text, Language::English)
            .unwrap();
        session.commit(edit).unwrap();
    }
    let edit = session.model().fill(&selection).unwrap();
    session.commit(edit).unwrap();
    assert_eq!(session.model().book.value(key("C3")), Value::Number(7.0));
    assert_eq!(
        session.model().edit_text(key("C2"), Language::English),
        "=A2*B2"
    );
    let edit = session
        .model()
        .restyle(&selection, |format| format.bold = true)
        .unwrap();
    session.commit(edit).unwrap();
    assert!(session.model().format(key("C2")).bold);
    assert!(!session.model().format(key("A2")).bold);
    assert_eq!(session.model().formats.len(), 2);
    let edit = session.model().clear(&selection).unwrap();
    session.commit(edit).unwrap();
    assert_eq!(session.model().book.value(key("C1")), Value::Blank);
    assert!(
        session.model().format(key("C1")).bold,
        "оформление остаётся"
    );
    assert_eq!(point(&session), None);
    session.undo();
    assert_eq!(point(&session), Some(37.5));
    let model = session.model();
    assert_eq!(model.data_edge(key("A1"), 1, 0), Cell::parse("A3").unwrap());
    assert_eq!(model.data_edge(key("A1"), 0, 1), Cell::parse("C1").unwrap());
    let whole = Selection {
        sheet,
        active: Cell::default(),
        anchor: Cell::new(1_000_000, 10),
    };
    assert!(model.fill(&whole).is_err());
}

#[test]
fn rejected_formula_changes_nothing() {
    let session = SheetsSession::new(workbook());
    let sheet = session.model().first_sheet().unwrap();
    let key = CellKey::new(sheet, Cell::new(0, 0));
    assert!(
        session
            .model()
            .enter(key, "=СУММ(", Language::Russian)
            .is_err()
    );
    assert_eq!(
        session.revision(),
        SheetsSession::new(workbook()).revision()
    );
}

#[test]
fn manual_calculation_is_explicit_and_undoable() {
    use ro_calc::{CalculationMode, CalculationState};
    let mut workbook = workbook();
    workbook.book.settings.mode = CalculationMode::Manual;
    let sheet = workbook.first_sheet().unwrap();
    let key = |address: &str| CellKey::new(sheet, Cell::parse(address).unwrap());
    let mut session = SheetsSession::new(workbook);
    let edit = session.model().set_value(key("A1"), Value::Number(4.0));
    session.commit(edit).unwrap();
    let total = |session: &SheetsSession| {
        let view = session.model().book.view(key("C1"));
        (view.value, view.state)
    };
    let stale = (Value::Number(37.5), CalculationState::Stale);
    assert_eq!(total(&session), stale);
    for all in [false, true] {
        session
            .commit(session.model().calculate(all, None))
            .unwrap();
        let current = (Value::Number(50.0), CalculationState::Current);
        assert_eq!(total(&session), current);
        assert!(session.undo());
        assert_eq!(total(&session), stale);
    }
}
