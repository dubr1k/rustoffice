//! Отчёт по диапазону строится на снимке книги и применяется одной правкой.

use ro_calc::{Area, Cell, CellKey, Range, Value};
use ro_i18n::{Language, Localize};
use ro_sheets::{
    Aggregate, DataKind, SheetsSession, Transform, TransformFilter, TransformTest, TransformTotal,
    Workbook,
};

fn source(book: &Workbook, range: &str) -> Area {
    Area::new(book.first_sheet().unwrap(), Range::parse(range).unwrap())
}

fn put(book: &mut Workbook, address: &str, value: Value) {
    let area = source(book, address);
    book.book
        .set_value(CellKey::new(area.sheet, area.range.start), value)
        .unwrap();
}

fn number(n: u32) -> Value {
    Value::Number(f64::from(n))
}

fn filter(column: u32, kind: DataKind, value: &str) -> TransformFilter {
    TransformFilter {
        column,
        kind,
        test: TransformTest::Equal,
        value: value.into(),
    }
}

fn sales() -> Transform {
    Transform {
        filters: vec![filter(3, DataKind::Number, "2024")],
        group_by: vec![1],
        totals: vec![TransformTotal {
            column: 4,
            function: Aggregate::Sum,
        }],
        order_by: Some(1),
        ..Transform::default()
    }
}

#[test]
fn full_sales_report_is_one_undo_step() {
    let mut book = Workbook::with_sheet("Sales").unwrap();
    let area = source(&book, "A1:D100001");
    for (at, title) in [
        ("A1", "Region"),
        ("B1", "Group"),
        ("C1", "Year"),
        ("D1", "Amount"),
    ] {
        put(&mut book, at, Value::text(title));
    }
    for i in 0..100_000 {
        let row = [i % 20, i / 20 % 12, 2023 + i / 240 % 3, 1 + (19 * i) % 127];
        for (c, n) in row.into_iter().enumerate() {
            let key = CellKey::new(area.sheet, Cell::new(i + 1, c as u32));
            book.book.set_value(key, number(n)).unwrap();
        }
    }
    let mut session = SheetsSession::new(book);
    let result = session
        .model()
        .clone()
        .transform_range(area, "Report", &sales(), &|| false)
        .unwrap();
    assert_eq!((result.matched, result.rows), (33_360, 20));
    assert_eq!(session.model().layouts.len(), 1);
    session.commit(result.edit).unwrap();
    let home = session.selection().sheet;
    let read = |r, c| {
        session
            .model()
            .book
            .value(CellKey::new(home, Cell::new(r, c)))
    };
    assert_eq!(read(1, 2), number(107_034));
    let mut sum = 0.0;
    for row in 1..=20 {
        assert_eq!(read(row, 1), number(1668));
        let Value::Number(amount) = read(row, 2) else {
            panic!("нет суммы")
        };
        sum += amount;
    }
    assert_eq!(sum, 2_134_994.0);
    assert!(session.undo());
    assert_eq!(session.model().layouts.len(), 1);
    assert!(session.redo());
    assert_eq!(session.model().layouts.len(), 2);
}

#[test]
fn typed_keys_and_duplicate_removal_do_not_merge_zero_text_and_blank() {
    let mut book = Workbook::with_sheet("Data").unwrap();
    let area = source(&book, "B1:B6");
    put(&mut book, "B1", Value::text("Key"));
    put(&mut book, "B2", number(0));
    put(&mut book, "B3", Value::text("0"));
    put(&mut book, "B4", Value::Bool(false));
    put(&mut book, "B5", number(0));
    let plan = Transform {
        distinct: true,
        ..Transform::default()
    };
    let result = book.transform_range(area, "Out", &plan, &|| false).unwrap();
    assert_eq!((result.matched, result.rows), (5, 4));
}

#[test]
fn manual_recalculation_reads_the_last_row_without_changing_the_source() {
    let mut book = Workbook::with_sheet("Data").unwrap();
    let area = source(&book, "A1:B102");
    put(&mut book, "A1", Value::text("Qty"));
    put(&mut book, "B1", Value::text("Sum"));
    put(&mut book, "A102", number(3));
    let key = CellKey::new(area.sheet, area.range.end);
    let mut session = SheetsSession::new(book);
    let edit = session
        .model()
        .enter(key, "=A102*2", Language::English)
        .unwrap();
    session.commit(edit).unwrap();
    let mut book = session.model().clone();
    book.book.settings.mode = ro_calc::CalculationMode::Manual;
    put(&mut book, "A102", number(4));
    let plan = Transform {
        filters: vec![filter(2, DataKind::Number, "8")],
        columns: vec![2],
        ..Transform::default()
    };
    let report = book.transform_range(area, "Out", &plan, &|| false).unwrap();
    assert_eq!(report.rows, 1);
    assert_eq!(report.preview[1], ["8"]);
    assert_eq!(session.model().book.value(key), number(6));
}

#[test]
fn invalid_input_cancel_and_protection_return_no_transaction() {
    let mut book = Workbook::with_sheet("Data").unwrap();
    let area = source(&book, "A1:D2");
    put(&mut book, "C2", number(2024));
    put(&mut book, "D2", Value::Error(ro_calc::ErrorKind::Ref));
    let build =
        |area, name: &str, stop| book.clone().transform_range(area, name, &sales(), &|| stop);
    assert!(
        build(area, "Out", false)
            .unwrap_err()
            .localize(Language::English)
            .contains("D2")
    );
    assert!(
        build(area, "Out", true)
            .unwrap_err()
            .localize(Language::English)
            .contains("cancel")
    );
    assert!(build(source(&book, "A1:C2"), "Out", false).is_err());
    assert!(build(source(&book, "A1:XFD1048576"), "Out", false).is_err());
    let mut session = SheetsSession::new(book);
    let edit = session.model().protect_structure(None).unwrap();
    session.commit(edit).unwrap();
    assert!(
        session
            .model()
            .clone()
            .transform_range(area, "Out", &Transform::default(), &|| false)
            .is_err()
    );
}

#[test]
fn same_serial_is_a_date_only_in_a_date_column_in_both_calendars() {
    for mac in [false, true] {
        let mut book = Workbook::with_sheet("Data").unwrap();
        book.book.settings.date_1904 = mac;
        let area = source(&book, "A1:A3");
        let day = if mac { 43830 } else { 45292 };
        put(&mut book, "A1", Value::text("Date"));
        put(&mut book, "A2", number(day));
        put(&mut book, "A3", number(day));
        let mut format = book.formats[0].clone();
        format.number = ro_sheets::NumberFormat::new("yyyy-mm-dd");
        let style = ro_sheets::StyleId(book.formats.len() as u32);
        book.formats.push(format);
        book.layouts[0].styles.insert(Cell::new(1, 0), style);
        let plan = Transform {
            filters: vec![filter(1, DataKind::Date, "2024-01-01")],
            ..Transform::default()
        };
        let mut session = SheetsSession::new(book);
        let result = session
            .model()
            .clone()
            .transform_range(area, "Dates", &plan, &|| false)
            .unwrap();
        assert_eq!(result.rows, 1);
        session.commit(result.edit).unwrap();
        let key = CellKey::new(session.selection().sheet, Cell::new(1, 0));
        assert!(session.model().format(key).number.is_date());
        assert_eq!(session.model().book.value(key), number(day));
    }
}

#[test]
fn several_totals_skip_blanks_and_count_every_matching_row() {
    let mut book = Workbook::with_sheet("Data").unwrap();
    let area = source(&book, "A1:C5");
    for (at, value) in [
        ("A2", "East"),
        ("A3", "East"),
        ("A4", "East"),
        ("A5", "East"),
        ("B2", "One"),
        ("B3", "One"),
        ("B4", "Two"),
        ("B5", "One"),
    ] {
        put(&mut book, at, Value::text(value));
    }
    put(&mut book, "C2", number(3));
    put(&mut book, "C3", number(9));
    let plan = Transform {
        group_by: vec![1, 2],
        totals: [Aggregate::Average, Aggregate::Min, Aggregate::Max]
            .map(|function| TransformTotal {
                column: 3,
                function,
            })
            .to_vec(),
        ..Transform::default()
    };
    let report = book.transform_range(area, "Out", &plan, &|| false).unwrap();
    assert_eq!(report.preview[1], ["East", "One", "3", "6", "3", "9"]);
    assert_eq!(report.preview[2], ["East", "Two", "1", "", "", ""]);
}

#[test]
fn total_without_group_keys_preserves_small_terms() {
    let mut book = Workbook::with_sheet("Data").unwrap();
    let area = source(&book, "A1:A4");
    for (at, value) in [("A2", 1e16), ("A3", 1.0), ("A4", -1e16)] {
        put(&mut book, at, Value::Number(value));
    }
    let plan = Transform {
        totals: vec![TransformTotal {
            column: 1,
            function: Aggregate::Sum,
        }],
        ..Transform::default()
    };
    let report = book.transform_range(area, "Out", &plan, &|| false).unwrap();
    assert_eq!(report.rows, 1);
    assert_eq!(report.preview[1], ["3", "1"]);
}

#[test]
fn hidden_merged_and_cancelled_ranges_never_publish_partial_results() {
    let mut book = Workbook::with_sheet("Data").unwrap();
    let area = source(&book, "A1:B302");
    let build =
        |book: Workbook| book.transform_range(area, "Out", &Transform::default(), &|| false);
    book.layouts[0].hidden_columns.insert(0);
    assert!(build(book.clone()).is_err());
    book.layouts[0].hidden_columns.clear();
    book.layouts[0].merged.push(Range::parse("A4:B4").unwrap());
    assert!(build(book.clone()).is_err());
    book.layouts[0].merged.clear();
    let seen = std::cell::Cell::new(0);
    let cancel = || {
        seen.set(seen.get() + 1);
        seen.get() > 100
    };
    assert!(
        book.clone()
            .transform_range(area, "Out", &Transform::default(), &cancel)
            .is_err()
    );
    let result = build(book).unwrap();
    assert_eq!(result.rows, 301);
    assert_eq!(result.preview.len(), 101);
}

fn by_city() -> Transform {
    Transform {
        split: Some(ro_sheets::SplitColumn {
            column: 1,
            delimiter: "|".into(),
            parts: 2,
        }),
        convert: vec![ro_sheets::ConvertColumn {
            column: 2,
            kind: DataKind::Number,
        }],
        filters: vec![filter(3, DataKind::Boolean, "true")],
        group_by: vec![1],
        totals: vec![TransformTotal {
            column: 2,
            function: Aggregate::Sum,
        }],
        ..Transform::default()
    }
}

#[test]
fn split_and_convert_before_filtering_and_aggregating() {
    let mut book = Workbook::with_sheet("Data").unwrap();
    let area = source(&book, "C3:D6");
    put(&mut book, "C3", Value::text("Город и цена"));
    for (row, value) in [(4, "Омск|2,5"), (5, "Омск|3.5"), (6, "Тула|10")] {
        put(&mut book, &format!("C{row}"), Value::text(value));
        put(&mut book, &format!("D{row}"), Value::Bool(row != 6));
    }
    let report = book
        .transform_range(area, "Report", &by_city(), &|| false)
        .unwrap();
    assert_eq!(report.preview[0][0], "Город и цена.1");
    assert_eq!(report.preview[1], ["Омск", "2", "6"]);
    assert_eq!((report.matched, report.rows), (2, 1));
}

#[test]
fn conversion_errors_report_source_addresses_without_partial_output() {
    let mut book = Workbook::with_sheet("Data").unwrap();
    let area = source(&book, "C3:D6");
    put(&mut book, "C4", Value::text("Омск|не число"));
    put(&mut book, "C5", Value::text("Омск|2|3"));
    put(&mut book, "C6", Value::text("Тула|NaN"));
    let error = book
        .transform_range(area, "Report", &by_city(), &|| false)
        .unwrap_err()
        .localize(Language::English);
    for address in ["C4", "C5", "C6"] {
        assert!(error.contains(address), "{error}");
    }
    assert!(!error.contains("Омск"));
}
