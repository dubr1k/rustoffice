//! Вводная ячейка бланка остаётся открытой после экспорта в ODS.

use ro_calc::{Cell, CellKey, Value};
use ro_codecs::Limits;
use ro_ledger::Ledger;
use ro_odf::OdfFile;
use ro_sheets::{SheetRight, SheetsSession};

const FORM: &str = r#"<?xml version="1.0"?>
<office:document xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0"
xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:of="urn:oasis:names:tc:opendocument:xmlns:of:1.2"
xmlns:loext="urn:org:documentfoundation:names:experimental:office:xmlns:loext:1.0" office:version="1.3" office:mimetype="application/vnd.oasis.opendocument.spreadsheet">
<office:automatic-styles>
<style:style style:name="input" style:family="table-cell"><style:table-cell-properties style:cell-protect="none"/></style:style>
<style:style style:name="output" style:family="table-cell"><style:table-cell-properties style:cell-protect="protected formula-hidden"/></style:style>
</office:automatic-styles>
<office:body><office:spreadsheet table:structure-protected="true">
<table:table table:name="Data" table:protected="true">
<loext:table-protection loext:select-protected-cells="false" loext:select-unprotected-cells="true" loext:use-autofilter="true"/>
<table:table-row>
<table:table-cell table:style-name="input" office:value-type="float" office:value="2"/>
<table:table-cell table:style-name="output" table:formula="of:=[.A1]*4" office:value-type="float" office:value="8"/>
</table:table-row>
<table:table-row><table:table-cell table:style-name="input"/></table:table-row>
</table:table>
</office:spreadsheet></office:body></office:document>"#;

fn read(data: &[u8]) -> Ledger {
    let source = OdfFile::open(data, Limits::default()).unwrap();
    let (book, notes) = ro_ods::read(&source).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    book
}

#[test]
fn edit_only_open_cells_and_preserve_hidden_formula() {
    let limits = Limits::default();
    let orig = read(FORM.as_bytes());
    let (file, book) = ro_ledger::open(&orig, &limits, Default::default()).unwrap();
    let mut session = SheetsSession::new(book);
    let sheet = session.model().first_sheet().unwrap();
    let key = |s| CellKey::new(sheet, Cell::parse(s).unwrap());
    assert!(session.model().is_locked(key("B1")));
    assert!(session.model().hides_formula(key("B1")));
    assert!(session.model().add_sheet(Some("Second"), None).is_err());
    assert!(!session.model().is_allowed(sheet, SheetRight::SelectLocked));
    assert!(session.model().is_allowed(sheet, SheetRight::Filter));
    let edit = session.model().set_value(key("B1"), Value::Number(99.));
    assert!(session.commit(edit).is_err());
    let edit = session.model().set_value(key("A1"), Value::Number(9.));
    session.commit(edit).unwrap();
    assert!(session.undo());
    assert_eq!(session.model().book.value(key("B1")), Value::Number(8.));
    assert!(session.redo());
    let edited = ro_ledger::read(
        file.write(session.model()).unwrap(),
        &limits,
        Default::default(),
    )
    .unwrap();
    let (ods, notes) = ro_ods::write(&edited, &limits).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    let copy = read(&ods);
    let (_, again) = ro_ledger::open(&copy, &limits, Default::default()).unwrap();
    assert_eq!(again.book.value(key("B1")), Value::Number(36.));
    assert!(again.hides_formula(key("B1")));
    assert!(again.is_locked(key("C1")));
    assert!(!again.is_locked(key("A2")));
    assert_eq!(again.protection, session.model().protection);
    assert_eq!(again.protection(sheet), session.model().protection(sheet));
}

#[test]
fn repeated_inputs_inherit_different_column_locks() {
    let original = FORM.split_once("<table:table-row>").unwrap().0;
    let data = format!(
        r#"{original}
<table:table-column table:default-cell-style-name="input"/>
<table:table-column table:default-cell-style-name="output"/>
<table:table-row table:number-rows-repeated="2"><table:table-cell table:number-columns-repeated="2" office:value-type="float" office:value="2"/></table:table-row>
</table:table></office:spreadsheet></office:body></office:document>"#
    );
    let ledger = read(data.as_bytes());
    let limits = Limits::default();
    let (copy, _) = ro_ods::write(&ledger, &limits).unwrap();
    let (_, book) = ro_ledger::open(&read(&copy), &limits, Default::default()).unwrap();
    let key = |s| CellKey::new(book.first_sheet().unwrap(), Cell::parse(s).unwrap());
    assert!(!book.is_locked(key("A1")));
    assert!(!book.is_locked(key("A2")));
    assert!(book.is_locked(key("B1")));
    assert!(book.is_locked(key("B2")));
}

#[test]
fn open_row_keeps_locked_exceptions_and_empty_inputs() {
    let data = FORM.replacen(
        "<table:table-row>",
        r#"<table:table-row table:default-cell-style-name="input">"#,
        1,
    );
    let limits = Limits::default();
    let ledger = read(data.as_bytes());
    let (copy, _) = ro_ods::write(&ledger, &limits).unwrap();
    let (_, book) = ro_ledger::open(&read(&copy), &limits, Default::default()).unwrap();
    let key = |s| CellKey::new(book.first_sheet().unwrap(), Cell::parse(s).unwrap());
    assert!(book.is_locked(key("B1")));
    assert!(!book.is_locked(key("C1")));
    assert!(!book.is_locked(key("XFD1")));
    assert!(book.is_locked(key("C2")));
}

#[test]
fn repeated_blank_inputs_do_not_unlock_the_whole_row() {
    let data = FORM.replace(
        r#"<table:table-cell table:style-name="input"/>"#,
        r#"<table:table-cell table:style-name="input" table:number-columns-repeated="100"/>"#,
    );
    let limits = Limits::default();
    let (copy, _) = ro_ods::write(&read(data.as_bytes()), &limits).unwrap();
    let (_, book) = ro_ledger::open(&read(&copy), &limits, Default::default()).unwrap();
    let sheet = book.first_sheet().unwrap();
    assert!(!book.is_locked(CellKey::new(sheet, Cell::new(1, 99))));
    assert!(book.is_locked(CellKey::new(sheet, Cell::new(1, 100))));
}

#[test]
fn protected_blank_ranges_still_obey_the_cell_limit() {
    let data = FORM.replace(
        r#"<table:table-row><table:table-cell table:style-name="input"/>"#,
        r#"<table:table-row table:number-rows-repeated="1000000"><table:table-cell table:style-name="input" table:number-columns-repeated="16384"/>"#,
    );
    let file = OdfFile::open(data.as_bytes(), Limits::default()).unwrap();
    assert!(matches!(
        ro_ods::read(&file),
        Err(ro_odf::OdfError::TooLarge)
    ));
}

#[test]
fn unsupported_restrictions_are_not_removed() {
    use ro_odf::OdfError;
    for flag in [
        r#"table:protected="true""#,
        r#"table:structure-protected="true""#,
    ] {
        let data = FORM.replace(flag, &format!(r#"{flag} table:protection-key="AA==""#));
        let file = OdfFile::open(data.as_bytes(), Limits::default()).unwrap();
        assert!(matches!(
            ro_ods::read(&file),
            Err(OdfError::TableProtection)
        ));
    }
    let mut ledger = read(FORM.as_bytes());
    let protection = ledger.sheets[0].extras.protection.as_mut().unwrap();
    protection.rights.insert(SheetRight::Sort);
    assert!(matches!(
        ro_ods::write(&ledger, &Limits::default()),
        Err(OdfError::TableProtection)
    ));
}

#[test]
fn export_does_not_weaken_very_hidden_sheets() {
    use ro_sheets::SheetVisibility;
    let mut ledger = read(FORM.as_bytes());
    let mut second = ledger.sheets[0].clone();
    second.name = "Other".into();
    second.visibility = SheetVisibility::Hidden;
    ledger.sheets.push(second);
    let limits = Limits::default();
    let (copy, _) = ro_ods::write(&ledger, &limits).unwrap();
    assert_eq!(read(&copy).sheets[1].visibility, SheetVisibility::Hidden);
    ledger.sheets[1].visibility = SheetVisibility::VeryHidden;
    assert!(matches!(
        ro_ods::write(&ledger, &limits),
        Err(ro_odf::OdfError::TableProtection)
    ));
}
