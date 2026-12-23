//! Фильтр строк, защита чужого фильтра и проверка итогов.

use ro_calc::{Range, Value};
use ro_sheets::EditError;

use crate::support::{Opened, Parts, open, original, part};

const SHEET: &str = "xl/worksheets/sheet1.xml";
const BOOK: &str = "xl/workbook.xml";

fn values<const N: usize>(list: [&str; N]) -> ro_sheets::ColumnFilter {
    ro_sheets::ColumnFilter::values(list.map(str::to_owned).into())
}

fn january() -> ro_sheets::ColumnFilter {
    ro_sheets::ColumnFilter::Values {
        list: ["2026-01".to_owned()].into(),
        group: Some(ro_sheets::DateGroup::Month),
    }
}

fn sample() -> Parts {
    let mut parts = Parts::default();
    parts.first = parts.first.replace(
        "</sheetData>",
        r#"<row r="3" ht="23" customHeight="1"><c r="A3"><v>7</v></c></row>
        <row r="5"><c r="A5"><v>3</v></c></row>
        <row r="6"><c r="A6"><f>SUBTOTAL(9,A2:A5)</f><v>13</v></c></row>
        <row r="7" hidden="1"><c r="A7"><v>101</v></c></row></sheetData>"#,
    );
    parts
}

impl Opened {
    fn filter(&mut self, value: &str) -> Result<(), EditError> {
        let sheet = self.key("Данные!A2").sheet;
        let range = Range::parse("A1:B5").unwrap();
        let edit = self.session.model().filter(sheet, range, 0, value)?;
        self.session.commit(edit)
    }

    fn filtered(&self) -> Vec<u32> {
        let sheet = self.key("Данные!A2").sheet;
        let data = self.session.model().book.sheet(sheet).unwrap();
        assert_eq!(data.hidden_rows.iter().copied().collect::<Vec<_>>(), [6]);
        data.filtered_rows.iter().copied().collect()
    }
}

#[test]
fn filter_round_trip_includes_missing_rows_and_recalculates() {
    let mut source = open(sample());
    source.filter("3").unwrap();
    assert_eq!(source.filtered(), [2, 3]);
    assert_eq!(source.value("Данные!A6"), Value::Number(6.0));
    assert!(source.session.undo());
    assert_eq!(source.value("Данные!A6"), Value::Number(13.0));
    assert_eq!(
        source.file.write(source.session.model()).unwrap(),
        source.bytes
    );
    assert!(source.session.redo());
    let (package, mut again) = source.save();
    assert_eq!(again.filtered(), [2, 3]);
    let sheet = part(&package, SHEET);
    assert!(
        sheet.contains(
            r#"<autoFilter ref="A1:B5"><filterColumn colId="0"><filters><filter val="3"/>"#
        )
    );
    assert!(sheet.contains(r#"filterMode="1""#));
    assert!(part(&package, BOOK).contains("_xlnm._FilterDatabase"));
    assert_eq!(
        part(&package, "xl/worksheets/sheet2.xml"),
        original(&source, "xl/worksheets/sheet2.xml")
    );
    again.filter("7").unwrap();
    assert_eq!(again.filtered(), [1, 3, 4]);
    assert_eq!(again.value("Данные!A6"), Value::Number(7.0));
    let (_, mut again) = again.save();
    let sheet = again.key("Данные!A2").sheet;
    let edit = again
        .session
        .model()
        .clear_filter(sheet, Range::parse("A1:B5").unwrap())
        .unwrap();
    again.session.commit(edit).unwrap();
    let (package, cleared) = again.save();
    assert!(cleared.filtered().is_empty());
    assert_eq!(cleared.value("Данные!A6"), Value::Number(13.0));
    assert!(!part(&package, SHEET).contains("autoFilter"));
    assert!(!part(&package, BOOK).contains("_xlnm._FilterDatabase"));
    assert!(again.session.undo());
    assert_eq!(again.filtered(), [1, 3, 4]);
    assert_eq!(again.value("Данные!A6"), Value::Number(7.0));
}

#[test]
fn filter_keeps_unknown_xml_and_manual_rows() {
    for tail in [
        r#"<autoFilter ref="A1:B5"><filterColumn colId="0"><colorFilter dxfId="0"/></filterColumn></autoFilter>"#,
        r#"<autoFilter ref="A1:B5"/>"#,
        r#"<sheetProtection sheet="1"/>"#,
        r#"<mergeCells count="1"><mergeCell ref="A3:B3"/></mergeCells>"#,
        "",
    ] {
        let mut parts = sample();
        if tail.is_empty() {
            parts.first = parts
                .first
                .replace(r#"<row r="3""#, r#"<row r="3" hidden="1""#);
        } else {
            parts.first = parts
                .first
                .replace("</sheetData>", &format!("</sheetData>{tail}"));
        }
        let mut opened = open(parts);
        assert!(opened.filter("3").is_err());
        assert_eq!(
            opened.file.write(opened.session.model()).unwrap(),
            opened.bytes
        );
    }
}

#[test]
fn filter_escapes_text_and_matches_without_case() {
    let mut source = open(sample());
    source.enter("Данные!A3", "Кофе & \"Чай\"");
    source.enter("Данные!A4", "кофе & \"чай\"");
    source.filter("Кофе & \"Чай\"").unwrap();
    let (package, again) = source.save();
    assert_eq!(again.filtered(), [1, 4]);
    assert!(part(&package, SHEET).contains("Кофе &amp; &quot;Чай&quot;"));
}

#[test]
fn filter_with_new_cells_empty_row_and_changed_structure() {
    let mut parts = Parts::default();
    parts.first = parts
        .first
        .replace("</sheetData>", r#"<row r="3"/></sheetData>"#);
    parts.workbook = "<definedNames/>".to_owned();
    let mut source = open(parts);
    source.enter("Данные!A3", "7");
    source.enter("Данные!A4", "3");
    source.enter("Данные!A5", "1");
    source.filter("3").unwrap();
    let (_, mut again) = source.save();
    let sheet = again.key("Данные!A2").sheet;
    let range = Range::parse("A1:B5").unwrap();
    let same = again.session.model().filter(sheet, range, 0, "3").unwrap();
    assert!(same.operations.is_empty());
    let insert = ro_calc::syntax::StructureEdit::InsertRows { at: 2, count: 1 };
    let edit = again.session.model().edit_structure(sheet, insert).unwrap();
    assert!(again.session.commit(edit).is_err());
    let edit = again.session.model().clear_filter(sheet, range).unwrap();
    again.session.commit(edit).unwrap();
    let edit = again.session.model().edit_structure(sheet, insert).unwrap();
    again.session.commit(edit).unwrap();
    let (package, saved) = again.save();
    assert!(!part(&package, SHEET).contains("autoFilter"));
    assert!(!part(&package, BOOK).contains("_xlnm._FilterDatabase"));
    assert_eq!(saved.value("Данные!A4"), Value::Number(7.0));
}

#[test]
fn filter_refuses_wider_scope_and_wrong_key() {
    let mut source = open(sample());
    let sheet = source.key("Данные!A2").sheet;
    source.filter("3").unwrap();
    let model = source.session.model();
    let range = Range::parse("A1:C5").unwrap();
    assert!(model.clear_filter(sheet, range).is_err());
    assert!(model.filter(sheet, range, 0, "7").is_err());
    let range = Range::parse("A1:B5").unwrap();
    assert!(model.filter(sheet, range, 2, "3").is_err());
    let key = source.key("Данные!A2");
    let edit = model.enter(key, "15", ro_i18n::Language::Russian).unwrap();
    assert!(source.session.commit(edit).is_err());
    assert_eq!(source.filtered(), [2, 3]);
}

#[test]
fn filter_values_combines_columns_and_locks_every_key() {
    let mut source = open(sample());
    for (address, value) in [
        ("Данные!B2", "чай"),
        ("Данные!B3", "Сок"),
        ("Данные!B5", "кофе"),
    ] {
        source.enter(address, value);
    }
    let sheet = source.key("Данные!A2").sheet;
    let range = Range::parse("A1:B5").unwrap();
    let filter = ro_sheets::RowFilter {
        range,
        columns: [(0, values(["3", "7"])), (1, values(["Чай", "сок"]))].into(),
    };
    let edit = source
        .session
        .model()
        .set_filter(sheet, filter.clone())
        .unwrap();
    source.session.commit(edit).unwrap();
    assert_eq!(source.filtered(), [3, 4]);
    assert_eq!(source.value("Данные!A6"), Value::Number(10.));
    assert!(source.session.undo());
    assert!(source.filtered().is_empty());
    assert!(source.session.redo());
    let (package, mut again) = source.save();
    assert_eq!(part(&package, SHEET).matches("<filterColumn ").count(), 2);
    assert_eq!(again.filtered(), [3, 4]);
    assert_eq!(
        again.session.model().layout(sheet).unwrap().filter,
        Some(filter)
    );
    for address in ["Данные!A2", "Данные!B5"] {
        let edit = again
            .session
            .model()
            .enter(again.key(address), "x", ro_i18n::Language::Russian)
            .unwrap();
        assert!(again.session.commit(edit).is_err());
    }
    let edit = again.session.model().clear_filter(sheet, range).unwrap();
    again.session.commit(edit).unwrap();
    assert_eq!(again.value("Данные!A6"), Value::Number(13.));
}

#[test]
fn filter_rejects_unstable_formula_even_if_another_key_hides_the_row() {
    let mut source = open(sample());
    source.enter("Данные!B2", "чай");
    source.enter("Данные!B3", "=ПРОМЕЖУТОЧНЫЕ.ИТОГИ(9;A2:A3)");
    let sheet = source.key("Данные!A2").sheet;
    let filter = ro_sheets::RowFilter {
        range: Range::parse("A1:B5").unwrap(),
        columns: [(0, values(["3"])), (1, values(["чай"]))].into(),
    };
    assert!(source.session.model().set_filter(sheet, filter).is_err());
    assert!(source.filtered().is_empty());
}

#[test]
fn filter_formatted_formula_round_trip_and_unlock_inputs() {
    let mut parts = sample();
    parts.first = parts.first.replace(
        r#"<c r="B2" s="1"><v>12.5</v>"#,
        r#"<c r="B2" s="1"><f>A2*2</f><v>6</v>"#,
    );
    let mut source = open(parts);
    let key = source.key("Данные!B2");
    let range = Range::parse("A1:B5").unwrap();
    let model = source.session.model();
    let value = model.filter_value(key).unwrap();
    assert_eq!(value, "6.00 ₽");
    assert_eq!(model.book.view(key).source, ro_calc::ValueSource::Cached);
    let edit = model.filter(key.sheet, range, 1, &value).unwrap();
    source.session.commit(edit).unwrap();
    assert_eq!(source.filtered(), [2, 3, 4]);
    assert_eq!(source.value("Данные!A6"), Value::Number(3.0));
    assert!(source.session.undo());
    assert!(source.filtered().is_empty());
    assert!(source.session.redo());
    let (package, mut again) = source.save();
    assert!(part(&package, SHEET).contains(r#"<filter val="6.00 ₽"/>"#));
    assert_eq!(again.filtered(), [2, 3, 4]);
    let input = again.key("Данные!A2");
    let change = again.session.model().set_value(input, Value::Number(4.0));
    assert!(again.session.commit(change).is_err());
    let clear = again
        .session
        .model()
        .clear_filter(key.sheet, range)
        .unwrap();
    again.session.commit(clear).unwrap();
    again.enter("Данные!A2", "4");
    assert_eq!(again.value("Данные!B2"), Value::Number(8.));
}

#[test]
fn filter_rejects_bad_cache_until_explicit_recalculation() {
    let mut parts = sample();
    parts.first = parts
        .first
        .replace(r#"<c r="A3"><v>7</v>"#, r#"<c r="A3"><f>A2*2</f><v>7</v>"#);
    let mut source = open(parts);
    assert!(source.filter("7").is_err());
    assert!(source.filtered().is_empty());
    assert_eq!(source.value("Данные!A3"), Value::Number(7.));
    let calculate = source.session.model().calculate(true, None);
    source.session.commit(calculate).unwrap();
    source.filter("6").unwrap();
    assert_eq!(source.filtered(), [1, 3, 4]);
    let (_, again) = source.save();
    assert_eq!(again.value("Данные!A3"), Value::Number(6.));
    assert_eq!(again.filtered(), [1, 3, 4]);
}

#[test]
fn filter_day_and_clock_round_trip() {
    let mut source = open(sample());
    for (row, date, time) in [
        (2, "21.12.2026", "12:30"),
        (3, "22.12.2026", "12:30"),
        (5, "21.12.2026", "13:30"),
    ] {
        source.enter(&format!("Данные!A{row}"), date);
        source.enter(&format!("Данные!C{row}"), time);
    }
    let key = source.key("Данные!C2");
    let range = Range::parse("A1:C5").unwrap();
    let model = source.session.model();
    assert_eq!(model.filter_value(key).unwrap(), "12:30:00");
    let filter = ro_sheets::RowFilter {
        range,
        columns: [(0, values(["2026-12-21"])), (2, values(["12:30:00"]))].into(),
    };
    let edit = model.set_filter(key.sheet, filter.clone()).unwrap();
    source.session.commit(edit).unwrap();
    assert_eq!(source.filtered(), [2, 3, 4]);
    let (package, again) = source.save();
    let xml = part(&package, SHEET);
    assert!(
        xml.contains(r#"<dateGroupItem year="2026" month="12" day="21" dateTimeGrouping="day"/>"#),
        "{xml}"
    );
    assert!(xml.contains(r#"<filter val="12:30:00"/>"#));
    assert_eq!(again.filtered(), [2, 3, 4]);
    assert_eq!(
        again.session.model().layout(key.sheet).unwrap().filter,
        Some(filter)
    );
}

#[test]
fn filter_chain_locks_all_inputs_and_restores_locks_on_undo() {
    let mut source = open(sample());
    source.enter("Данные!B2", "=A2*2");
    source.enter("Данные!C2", "=B2+1");
    source.enter("Данные!D2", "=C2+B2");
    let sheet = source.key("Данные!D2").sheet;
    let range = Range::parse("A1:D5").unwrap();
    let edit = source
        .session
        .model()
        .filter(sheet, range, 3, "13")
        .unwrap();
    source.session.commit(edit).unwrap();
    let (_, mut again) = source.save();
    assert_eq!(again.filtered(), [2, 3, 4]);
    let clear = again.session.model().clear_filter(sheet, range).unwrap();
    again.session.commit(clear).unwrap();
    assert!(again.session.undo());
    for address in ["Данные!A2", "Данные!B2", "Данные!C2"] {
        let edit = again
            .session
            .model()
            .set_value(again.key(address), Value::Number(99.));
        assert!(again.session.commit(edit).is_err());
    }
    assert!(again.session.redo());
    again.enter("Данные!A2", "4");
    assert_eq!(again.value("Данные!D2"), Value::Number(17.));
}

#[test]
fn filter_chain_rejects_bad_intermediate_cache_cycle_and_unstable_function() {
    for (expr, cached) in [("A2*2", 7), ("C2+1", 6), ("SUBTOTAL(9,A2:A3)", 10)] {
        let mut parts = sample();
        parts.first = parts.first.replace(
            r#"<c r="B2" s="1"><v>12.5</v></c>"#,
            &format!(
                r#"<c r="B2"><f>{expr}</f><v>{cached}</v></c><c r="C2"><f>B2*0+1</f><v>1</v></c>"#
            ),
        );
        let source = open(parts);
        let sheet = source.key("Данные!C2").sheet;
        let range = Range::parse("A1:C5").unwrap();
        assert!(
            source.session.model().filter(sheet, range, 2, "1").is_err(),
            "{expr}"
        );
        assert_eq!(
            source.file.write(source.session.model()).unwrap(),
            source.bytes
        );
    }
}

#[test]
fn filter_day_handles_both_excel_calendars() {
    for (mac, serial, expected) in [(false, 60.0, "1900-02-29"), (true, 0.0, "1904-01-01")] {
        let mut source = open(sample());
        let mut model = source.session.model().clone();
        model.book.settings.date_1904 = mac;
        source.session = ro_sheets::SheetsSession::new(model);
        let key = source.key("Данные!C2");
        let edit = source.session.model().set_value(key, Value::Number(serial));
        source.session.commit(edit).unwrap();
        let selection = ro_sheets::Selection::cell(key);
        let style = source
            .session
            .model()
            .restyle(&selection, |style| {
                style.number = ro_sheets::NumberFormat::new("yyyy-mm-dd")
            })
            .unwrap();
        source.session.commit(style).unwrap();
        let model = source.session.model();
        assert_eq!(model.filter_value(key).unwrap(), expected);
        let edit = model
            .filter(key.sheet, Range::parse("A1:C5").unwrap(), 2, expected)
            .unwrap();
        source.session.commit(edit).unwrap();
        let (_, again) = source.save();
        assert_eq!(again.filtered(), [2, 3, 4]);
        assert_eq!(again.session.model().filter_value(key).unwrap(), expected);
    }
}

#[test]
fn filter_groups_month_and_year_preserve_hidden_rows_and_undo() {
    use ro_sheets::{DateGroup, Selection};
    let mut source = open(sample());
    for (row, date) in [
        (2, "06.01.2026"),
        (3, "25.01.2026"),
        (4, "08.02.2026"),
        (5, "07.01.2025"),
    ] {
        source.enter(&format!("Данные!C{row}"), date);
    }
    let key = source.key("Данные!C2");
    let range = Range::parse("A1:C5").unwrap();
    let month = ro_sheets::RowFilter {
        range,
        columns: [(2, january())].into(),
    };
    let edit = source
        .session
        .model()
        .set_filter(key.sheet, month.clone())
        .unwrap();
    source.session.commit(edit).unwrap();
    assert_eq!(source.filtered(), [3, 4]);
    let (package, mut again) = source.save();
    let xml = part(&package, SHEET);
    assert!(
        xml.contains(r#"<dateGroupItem year="2026" month="1" dateTimeGrouping="month"/>"#),
        "{xml}"
    );
    assert_eq!(again.filtered(), [3, 4]);
    let current = again
        .session
        .model()
        .layout(key.sheet)
        .unwrap()
        .filter
        .as_ref();
    assert_eq!(current, Some(&month));
    let edit = again
        .session
        .model()
        .filter_grouped_samples(&Selection::cell(key), Some(DateGroup::Year))
        .unwrap();
    again.session.commit(edit).unwrap();
    assert_eq!(again.filtered(), [4]);
    assert!(again.session.undo());
    assert_eq!(again.filtered(), [3, 4]);
    assert!(again.session.redo());
    let (package, mut saved) = again.save();
    assert_eq!(saved.filtered(), [4]);
    assert!(
        part(&package, SHEET).contains(r#"<dateGroupItem year="2026" dateTimeGrouping="year"/>"#)
    );
    let edit = saved
        .session
        .model()
        .filter_samples(&Selection::cell(key))
        .unwrap();
    saved.session.commit(edit).unwrap();
    let (_, day) = saved.save();
    assert!(
        day.session
            .model()
            .layout(key.sheet)
            .unwrap()
            .filter
            .as_ref()
            .unwrap()
            .columns
            .values()
            .all(|own| own.group().is_none())
    );
    assert_eq!(day.filtered(), [2, 3, 4]);
}

#[test]
fn filter_groups_do_not_reinterpret_plain_years_or_times() {
    let mut source = open(sample());
    source.enter("Данные!C2", "2026");
    source.enter("Данные!C3", "15:30");
    for cell in ["Данные!C2", "Данные!C3"] {
        let selection = ro_sheets::Selection::cell(source.key(cell));
        assert!(
            source
                .session
                .model()
                .filter_grouped_samples(&selection, Some(ro_sheets::DateGroup::Year))
                .is_err()
        );
    }
    let key = source.key("Данные!C2");
    let range = Range::parse("A1:C5").unwrap();
    let edit = source
        .session
        .model()
        .filter(key.sheet, range, 2, "2026")
        .unwrap();
    source.session.commit(edit).unwrap();
    let (package, again) = source.save();
    assert_eq!(again.filtered(), [2, 3, 4]);
    assert!(part(&package, SHEET).contains(r#"<filter val="2026"/>"#));
}

#[test]
fn filter_groups_accept_quoted_sheet_and_explicit_standard_buttons() {
    let mut source = open(sample());
    source.enter("Данные!C2", "06.01.2026");
    let key = source.key("Данные!C2");
    let range = Range::parse("A1:C5").unwrap();
    let month = ro_sheets::RowFilter {
        range,
        columns: [(2, january())].into(),
    };
    let edit = source
        .session
        .model()
        .set_filter(key.sheet, month.clone())
        .unwrap();
    source.session.commit(edit).unwrap();
    let (mut package, _) = source.save();
    let book = part(&package, BOOK).replace("Данные!$A$1:$C$5", "'Данные'!$A$1:$C$5");
    package.replace(BOOK, book.into_bytes()).unwrap();
    let sheet = part(&package, SHEET);
    for (buttons, valid) in [
        (r#"hiddenButton="0" showButton="1""#, true),
        (r#"hiddenButton="1""#, false),
        (r#"showButton="0""#, false),
        (r#"custom="1""#, false),
    ] {
        let xml = sheet.replace("<filterColumn ", &format!("<filterColumn {buttons} "));
        package.replace(SHEET, xml.into_bytes()).unwrap();
        let bytes = package.to_bytes().unwrap();
        let (file, model) = ro_xlsx::XlsxFile::open(
            bytes.clone(),
            ro_codecs::Limits::default(),
            crate::support::environment(),
        )
        .unwrap();
        assert_eq!(
            model.layout(key.sheet).unwrap().filter.as_ref(),
            valid.then_some(&month)
        );
        assert_eq!(model.clear_filter(key.sheet, range).is_ok(), valid);
        assert_eq!(file.write(&model).unwrap(), bytes);
    }
}

#[test]
fn filter_mixed_calendar_groups_roundtrip_and_clear() {
    use ro_sheets::{DateGroup, Selection};
    let mut source = open(sample());
    for (row, date) in [
        (2, "29.02.2024"),
        (3, "28.02.2024"),
        (4, "08.02.2026"),
        (5, "07.01.2025"),
    ] {
        source.enter(&format!("Данные!C{row}"), date);
    }
    let key = source.key("Данные!C2");
    let selection = Selection::cell(key);
    let style = source
        .session
        .model()
        .restyle(&selection, |style| {
            style.number = ro_sheets::NumberFormat::new(r"dd\.mm\.yyyy");
        })
        .unwrap();
    source.session.commit(style).unwrap();
    // Итог и вручную скрытая строка находятся сразу за таблицей.
    let first = ro_sheets::RowFilter {
        range: Range::parse("A1:C5").unwrap(),
        columns: [(0, values(["3", "7"]))].into(),
    };
    let edit = source.session.model().set_filter(key.sheet, first).unwrap();
    source.session.commit(edit).unwrap();
    assert_eq!(source.filtered(), [3]);
    let book = source.session.model();
    for invalid in [
        "2024, 2024",
        "2024-02-29,2024-02-28",
        "2024,2025-02-29",
        "2024,",
        "2024,2024-01,2024-01",
    ] {
        assert!(book.filter_calendar(&selection, invalid).is_err());
    }
    let edit = book
        .filter_calendar(&selection, "2026, 2024-02-29, 2025-01")
        .unwrap();
    source.session.commit(edit).unwrap();
    assert_eq!(source.filtered(), [2, 3]);
    assert!(source.session.undo());
    assert_eq!(source.filtered(), [3]);
    assert!(source.session.redo());
    let (package, mut again) = source.save();
    assert_eq!(again.filtered(), [2, 3]);
    let xml = part(&package, SHEET);
    for marker in [
        r#"<dateGroupItem year="2024" month="2" day="29" dateTimeGrouping="day"/>"#,
        r#"<dateGroupItem year="2025" month="1" dateTimeGrouping="month"/>"#,
        r#"<dateGroupItem year="2026" dateTimeGrouping="year"/>"#,
    ] {
        assert!(xml.contains(marker), "{xml}");
    }
    let book = again.session.model();
    let filter = book.layout(key.sheet).unwrap().filter.as_ref().unwrap();
    assert_eq!(filter.columns[&2].group(), Some(DateGroup::Mixed));
    let clear = book.clear_filter(key.sheet, filter.range).unwrap();
    again.session.commit(clear).unwrap();
    let (_, cleared) = again.save();
    assert!(cleared.filtered().is_empty());
}

#[test]
fn excel_filter_uid_survives_change_and_does_not_block_clear() {
    let mut source = open(sample());
    source.filter("3").unwrap();
    let (mut pkg, _) = source.save();
    let sheet = part(&pkg, SHEET);
    let uid = r#"rev:uid="{00000000-0009-0000-0000-000000000000}""#;
    for (ns, valid) in [
        (
            "http://schemas.microsoft.com/office/spreadsheetml/2014/revision",
            true,
        ),
        ("urn:unknown", false),
    ] {
        let xml = sheet.replace(
            "<autoFilter ",
            &format!(r#"<autoFilter xmlns:rev="{ns}" {uid} "#),
        );
        pkg.replace(SHEET, xml.into_bytes()).unwrap();
        let bytes = pkg.to_bytes().unwrap();
        let (file, book) = ro_xlsx::XlsxFile::open(
            bytes.clone(),
            ro_codecs::Limits::default(),
            crate::support::environment(),
        )
        .unwrap();
        let mut opened = Opened {
            file,
            session: ro_sheets::SheetsSession::new(book),
            bytes,
        };
        assert_eq!(opened.filter("7").is_ok(), valid);
        if valid {
            let (changed, mut again) = opened.save();
            assert!(part(&changed, SHEET).contains(uid));
            let sheet_id = again.key("Данные!A2").sheet;
            let edit = again
                .session
                .model()
                .clear_filter(sheet_id, Range::parse("A1:B5").unwrap())
                .unwrap();
            again.session.commit(edit).unwrap();
            assert!(again.save().1.filtered().is_empty());
        }
    }
}

#[test]
fn filter_conditions_keep_their_meaning_in_the_file() {
    use ro_i18n::Language;
    use ro_sheets::{FilterKind, Join};
    let build = |kind: FilterKind, first: &str, second: &str| {
        let built = kind.build(first, second, Language::Russian, 46_000.0);
        built.unwrap()
    };
    let greater = build(FilterKind::Greater, "2", "");
    let less = build(FilterKind::Less, "7", "");
    let cases = [
        (
            greater.clone(),
            vec![3],
            r#"<customFilters><customFilter operator="greaterThan" val="2"/></customFilters>"#,
        ),
        (
            greater.joined(Join::And, less).unwrap(),
            vec![2, 3],
            r#"<customFilters and="1">"#,
        ),
        (
            build(FilterKind::Between, "4", "8"),
            vec![1, 3, 4],
            r#"operator="lessThanOrEqual" val="8""#,
        ),
        (
            build(FilterKind::Top, "1", ""),
            vec![1, 3, 4],
            r#"<top10 val="1" filterVal="7"/>"#,
        ),
        (
            build(FilterKind::Bottom, "1", ""),
            vec![2, 3],
            r#"<top10 top="0" val="1" filterVal="3"/>"#,
        ),
        (
            build(FilterKind::AboveAverage, "", ""),
            vec![1, 3, 4],
            r#"<dynamicFilter type="aboveAverage" val="#,
        ),
        (
            build(FilterKind::Blank, "", ""),
            vec![1, 2, 4],
            r#"<filters blank="1"/>"#,
        ),
        (
            build(FilterKind::NotBlank, "", ""),
            vec![3],
            r#"<customFilter operator="notEqual" val=" "/>"#,
        ),
    ];
    for (own, hidden, xml) in cases {
        let mut source = open(sample());
        let key = source.key("Данные!A2");
        let filter = ro_sheets::RowFilter {
            range: Range::parse("A1:B5").unwrap(),
            columns: [(0, own)].into(),
        };
        let edit = source.session.model().set_filter(key.sheet, filter.clone());
        source.session.commit(edit.unwrap()).unwrap();
        assert_eq!(source.filtered(), hidden, "{xml}");
        let (package, again) = source.save();
        let sheet = part(&package, SHEET);
        assert!(sheet.contains(xml), "{xml}: {sheet}");
        assert_eq!(again.filtered(), hidden);
        let model = again.session.model();
        assert_eq!(model.layout(key.sheet).unwrap().filter, Some(filter));
    }
}

#[test]
fn a_quarter_is_written_as_three_months() {
    use ro_sheets::Selection;
    let mut source = open(sample());
    for (row, date) in [
        (2, "06.05.2026"),
        (3, "25.06.2026"),
        (4, "08.07.2026"),
        (5, "10.04.2026"),
    ] {
        source.enter(&format!("Данные!C{row}"), date);
    }
    let selection = Selection::cell(source.key("Данные!C2"));
    // Итог и скрытая вручную строка стоят сразу за таблицей.
    let first = ro_sheets::RowFilter {
        range: Range::parse("A1:C5").unwrap(),
        columns: [(0, values(["3", "7"]))].into(),
    };
    let edit = source.session.model().set_filter(selection.sheet, first);
    source.session.commit(edit.unwrap()).unwrap();
    let edit = source.session.model().filter_quarters(&selection).unwrap();
    source.session.commit(edit).unwrap();
    assert_eq!(source.filtered(), [3]);
    let (package, again) = source.save();
    let sheet = part(&package, SHEET);
    assert_eq!(sheet.matches("dateTimeGrouping=\"month\"").count(), 3);
    let text = again.session.model();
    let text = text.filter_text(selection.sheet, ro_i18n::Language::Russian);
    assert_eq!(text.unwrap(), "A = 3, 7 · C (месяц) = 2026-Q2");
}
