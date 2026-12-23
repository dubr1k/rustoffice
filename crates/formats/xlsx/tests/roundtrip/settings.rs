//! Параметры календаря и расчёта книги при повторном открытии.

use ro_calc::{CalculationMode, Cell, CellKey, Settings, Value};
use ro_codecs::Limits;
use ro_opc::Package;
use ro_xlsx::XlsxFile;

use crate::support::{environment, part};

const BOOK: &str = "xl/workbook.xml";

#[test]
fn date_system_survives_saving_a_new_workbook_and_recalculation() {
    let (file, mut model) = XlsxFile::blank(environment()).unwrap();
    model.book.settings.date_1904 = true;
    let key = CellKey::new(model.first_sheet().unwrap(), Cell::new(0, 0));
    model.book.enter_formula(key, "=ДАТА(1904;1;1)").unwrap();
    model.book.calculate_all();
    assert_eq!(model.book.value(key), Value::Number(0.0));

    let bytes = file.write(&model).unwrap();
    let (loaded, mut saved) =
        XlsxFile::open(bytes.clone(), Limits::default(), environment()).unwrap();
    assert!(saved.book.settings.date_1904);
    saved.book.calculate_all();
    assert_eq!(saved.book.value(key), Value::Number(0.0));
    let xml = part(&Package::open(bytes, Limits::default()).unwrap(), BOOK);
    assert!(
        xml.contains(r#"<workbookPr date1904="1"/><sheets>"#),
        "{xml}"
    );

    saved.book.settings.date_1904 = false;
    saved.book.calculate_all();
    let (_, mut reopened) = XlsxFile::open(
        loaded.write(&saved).unwrap(),
        Limits::default(),
        environment(),
    )
    .unwrap();
    assert!(!reopened.book.settings.date_1904);
    reopened.book.calculate_all();
    assert_eq!(reopened.book.value(key), Value::Number(1462.0));
}

#[test]
fn changing_only_settings_keeps_unrelated_parts_and_attributes() {
    let (file, model) = XlsxFile::blank(environment()).unwrap();
    let mut source = Package::open(file.write(&model).unwrap(), Limits::default()).unwrap();
    let xml = part(&source, BOOK)
        .replace("<sheets>", r#"<fileVersion appName="xl"/><workbookPr date1904="true" defaultThemeVersion="123"/><sheets>"#)
        .replace("</workbook>", r#"<calcPr calcId="908" calcMode="manual" refMode="R1C1"/></workbook>"#);
    source.replace(BOOK, xml.into_bytes()).unwrap();
    let original = source.to_bytes().unwrap();
    let (file, mut model) =
        XlsxFile::open(original.clone(), Limits::default(), environment()).unwrap();
    assert!(model.book.settings.date_1904);
    assert_eq!(file.write(&model).unwrap(), original);

    model.book.settings = Settings {
        date_1904: false,
        iterate: true,
        max_iterations: 17,
        max_change: 0.0002,
        mode: CalculationMode::Manual,
    };
    let bytes = file.write(&model).unwrap();
    let (_, saved) = XlsxFile::open(bytes.clone(), Limits::default(), environment()).unwrap();
    assert_eq!(saved.book.settings, model.book.settings);
    let output = Package::open(bytes, Limits::default()).unwrap();
    let xml = part(&output, BOOK);
    for marker in [
        r#"defaultThemeVersion="123""#,
        r#"calcId="908""#,
        r#"refMode="R1C1""#,
    ] {
        assert!(xml.contains(marker), "{xml}");
    }
    assert!(!xml.contains("fullCalcOnLoad"));
    assert_eq!(xml.matches("<workbookPr ").count(), 1);
    for name in source.part_names().filter(|name| *name != BOOK) {
        assert_eq!(
            source.part(name).unwrap(),
            output.part(name).unwrap(),
            "{name}"
        );
    }
}

#[test]
fn creates_and_resets_calculation_properties_without_touching_cells() {
    let (file, mut model) = XlsxFile::blank(environment()).unwrap();
    model.book.settings = Settings {
        mode: CalculationMode::Manual,
        iterate: true,
        max_iterations: 12,
        max_change: 0.01,
        ..Settings::default()
    };
    let data = file.write(&model).unwrap();
    let (file, mut restored) = XlsxFile::open(data, Limits::default(), environment()).unwrap();
    assert_eq!(restored.book.settings, model.book.settings);
    restored.book.settings = Settings::default();
    let bytes = file.write(&restored).unwrap();
    let (_, saved) = XlsxFile::open(bytes.clone(), Limits::default(), environment()).unwrap();
    assert_eq!(saved.book.settings, Settings::default());
    let xml = part(&Package::open(bytes, Limits::default()).unwrap(), BOOK);
    assert!(xml.contains(r#"fullCalcOnLoad="1""#));
}

#[test]
fn calendar_is_inserted_in_schema_order_without_overwriting_an_automatic_mode() {
    let (file, model) = XlsxFile::blank(environment()).unwrap();
    let mut source = Package::open(file.write(&model).unwrap(), Limits::default()).unwrap();
    let xml = part(&source, BOOK)
        .replace(
            "<sheets>",
            r#"<fileVersion appName="xl"/><fileSharing/><bookViews/><sheets>"#,
        )
        .replace(
            "</workbook>",
            r#"<calcPr calcMode="autoNoTable" fullCalcOnLoad="0"/></workbook>"#,
        );
    source.replace(BOOK, xml.into_bytes()).unwrap();
    let (file, mut model) =
        XlsxFile::open(source.to_bytes().unwrap(), Limits::default(), environment()).unwrap();
    model.book.settings.date_1904 = true;
    let data = file.write(&model).unwrap();
    let xml = part(&Package::open(data, Limits::default()).unwrap(), BOOK);
    assert!(
        xml.contains(r#"<fileSharing/><workbookPr date1904="1"/><bookViews/>"#),
        "{xml}"
    );
    assert!(
        xml.contains(r#"<calcPr calcMode="autoNoTable" fullCalcOnLoad="1"/>"#),
        "{xml}"
    );
}

#[test]
fn rejects_invalid_iteration_thresholds() {
    let (file, mut model) = XlsxFile::blank(environment()).unwrap();
    for invalid in [-1.0, f64::NAN, f64::INFINITY] {
        model.book.settings.max_change = invalid;
        assert!(matches!(
            file.write(&model),
            Err(ro_xlsx::XlsxError::Unsupported(_))
        ));
    }
}
