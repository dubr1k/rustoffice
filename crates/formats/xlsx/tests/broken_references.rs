//! Зафиксировано поведение RustOffice. Эталон Excel пока не получен.

use ro_calc::syntax::StructureEdit;
use ro_calc::{Cell, CellKey, Environment, ErrorKind, Value, ValueSource};
use ro_codecs::Limits;
use ro_i18n::Language;
use ro_sheets::{SheetsSession, Workbook};
use ro_xlsx::XlsxFile;

fn reopen(file: &XlsxFile, model: &Workbook) -> (XlsxFile, Workbook) {
    XlsxFile::open(
        file.write(model).unwrap(),
        Limits::default(),
        Environment::default(),
    )
    .unwrap()
}

fn source(model: &Workbook) -> CellKey {
    let sheet = model.book.sheet_by_name("Data").unwrap();
    CellKey::new(sheet.id, Cell::new(1, 1))
}

fn fixture() -> (XlsxFile, SheetsSession) {
    let (file, model) = XlsxFile::blank(Environment::default()).unwrap();
    let mut session = SheetsSession::new(model);
    let add = session.model().add_sheet(Some("Data"), None).unwrap();
    session.commit(add).unwrap();
    let report = session.model().first_sheet().unwrap();
    for (key, text) in [
        (source(session.model()), "7"),
        (CellKey::new(report, Cell::new(0, 0)), "=Data!B2"),
        (CellKey::new(report, Cell::new(1, 0)), "=COUNT(Data!B2)"),
        (CellKey::new(report, Cell::new(2, 0)), "=COUNT(#REF!)"),
    ] {
        let edit = session.model().enter(key, text, Language::English).unwrap();
        session.commit(edit).unwrap();
    }
    let (file, model) = reopen(&file, session.model());
    check(&model, "Data!B2", true);
    (file, SheetsSession::new(model))
}

fn check(model: &Workbook, reference: &str, intact: bool) {
    let mut book = model.book.clone();
    book.calculate_all();
    let report = model.first_sheet().unwrap();
    let direct = if intact {
        Value::Number(7.0)
    } else {
        Value::Error(ErrorKind::Ref)
    };
    for (row, formula, expected) in [
        (0, format!("={reference}"), direct),
        (
            1,
            format!("=COUNT({reference})"),
            Value::Number(if intact { 1.0 } else { 0.0 }),
        ),
        (2, "=COUNT(#REF!)".to_owned(), Value::Number(0.0)),
    ] {
        let view = book.view(CellKey::new(report, Cell::new(row, 0)));
        assert_eq!(view.formula.unwrap().display(Language::English), formula);
        assert_eq!(view.source, ValueSource::Computed, "{formula}");
        assert_eq!(view.value, expected, "{formula}");
    }
}

fn after_deletion(file: &XlsxFile, session: &mut SheetsSession, reference: &str) {
    check(session.model(), reference, false);
    check(&reopen(file, session.model()).1, reference, false);
    assert!(session.undo());
    check(session.model(), "Data!B2", true);
    assert!(session.redo());
    check(session.model(), reference, false);
}

fn after_replacement(file: &XlsxFile, session: &mut SheetsSession, reference: &str) {
    let model = session.model();
    let edit = model.enter(source(model), "99", Language::English).unwrap();
    session.commit(edit).unwrap();
    check(session.model(), reference, false);
    let (_, saved) = reopen(file, session.model());
    assert_eq!(saved.book.value(source(&saved)), Value::Number(99.0));
    check(&saved, reference, false);
}

#[test]
fn reinserting_a_row_or_column_does_not_restore_references() {
    for (delete, insert) in [
        (
            StructureEdit::DeleteRows { at: 1, count: 1 },
            StructureEdit::InsertRows { at: 1, count: 1 },
        ),
        (
            StructureEdit::DeleteColumns { at: 1, count: 1 },
            StructureEdit::InsertColumns { at: 1, count: 1 },
        ),
    ] {
        let (file, mut session) = fixture();
        let data = source(session.model()).sheet;
        let edit = session.model().edit_structure(data, delete).unwrap();
        session.commit(edit).unwrap();
        after_deletion(&file, &mut session, "Data!#REF!");
        let edit = session.model().edit_structure(data, insert).unwrap();
        session.commit(edit).unwrap();
        after_replacement(&file, &mut session, "Data!#REF!");
    }
}

#[test]
fn recreating_the_sheet_in_the_same_position_does_not_restore_references() {
    let (file, mut session) = fixture();
    let data = source(session.model()).sheet;
    let edit = session.model().remove_sheet(data).unwrap();
    session.commit(edit).unwrap();
    after_deletion(&file, &mut session, "#REF!");
    let edit = session.model().add_sheet(Some("Data"), None).unwrap();
    session.commit(edit).unwrap();
    after_replacement(&file, &mut session, "#REF!");
}
