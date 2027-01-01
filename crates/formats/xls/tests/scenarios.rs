//! Импорт XLS проходит через XLSX и тот же редактор, что работает в окне.

use ro_calc::syntax::StructureEdit;
use ro_calc::{Cell, CellKey, Range, Value};
use ro_codecs::Limits;
use ro_i18n::Language;
use ro_sheets::{SheetsSession, Workbook};
use ro_xlsx::XlsxFile;

fn export(file: &XlsxFile, book: &Workbook) -> Result<Vec<u8>, ro_xls::XlsError> {
    let limits = Limits::default();
    let ledger = ro_ledger::read(file.write(book).unwrap(), &limits, Default::default()).unwrap();
    let (bytes, notes) = ro_xls::write(&ledger, None, Language::English, &limits)?;
    assert!(notes.is_empty(), "{notes:?}");
    Ok(bytes)
}

fn open(bytes: &[u8]) -> (XlsxFile, SheetsSession) {
    let limits = Limits::default();
    let root = ro_compound::open(bytes, &limits).unwrap();
    let read = ro_xls::read(&root, &[]).unwrap();
    assert!(read.notices.is_empty(), "{:?}", read.notices);
    let (file, book) = ro_ledger::open(&read.ledger, &limits, Default::default()).unwrap();
    (file, SheetsSession::new(book))
}

#[test]
fn edit_move_show_and_undo_scenarios_in_xls() {
    let (file, book) = XlsxFile::blank(Default::default()).unwrap();
    let mut session = SheetsSession::new(book);
    let sheet = session.model().first_sheet().unwrap();
    let key = |addr| CellKey::new(sheet, Cell::parse(addr).unwrap());
    for (addr, input) in [
        ("A1", "Доход"),
        ("A2", "2"),
        ("B2", "3"),
        ("C2", "=A2*B2"),
        ("C4", "Январь"),
    ] {
        let edit = session
            .model()
            .enter(key(addr), input, Language::English)
            .unwrap();
        session.commit(edit).unwrap();
    }
    let place = (sheet, Range::parse("A2:B2").unwrap());
    for (name, a, b) in [("Рост", 5., 10.5), ("Base", 2., 3.)] {
        let values = Some(vec![Value::Number(a), Value::Number(b)]);
        let edit = session
            .model()
            .set_scenario(place, name, values, Some("План 4"))
            .unwrap();
        session.commit(edit).unwrap();
    }
    let initial = export(&file, session.model()).unwrap();
    let (file, mut session) = open(&initial);
    assert_eq!(session.model().scenarios(sheet).len(), 2);
    let show = session.model().show_scenario(sheet, "рост").unwrap();
    session.commit(show).unwrap();
    assert_eq!(session.model().book.value(key("C2")), Value::Number(52.5));
    assert!(session.undo());
    assert_eq!(session.model().book.value(key("C2")), Value::Number(6.));
    assert!(session.redo());
    let insert = StructureEdit::InsertRows { at: 1, count: 1 };
    let edit = session.model().edit_structure(sheet, insert).unwrap();
    session.commit(edit).unwrap();
    let edit = session
        .model()
        .set_scenario(
            (sheet, Range::parse("A3:A3").unwrap()),
            "Рост",
            Some(vec![Value::Number(7.)]),
            Some("Обновлён"),
        )
        .unwrap();
    session.commit(edit).unwrap();
    let edit = session
        .model()
        .set_scenario(
            (sheet, Range::parse("C5:C5").unwrap()),
            "Рост",
            Some(vec![Value::text("Февраль")]),
            Some("Обновлён"),
        )
        .unwrap();
    session.commit(edit).unwrap();
    let result = export(&file, session.model()).unwrap();
    let (_, mut again) = open(&result);
    assert_eq!(again.model().book.value(key("C5")), Value::text("Январь"));
    assert_eq!(
        again.model().book.formula(key("C3")).unwrap().source,
        "A3*B3"
    );
    let own = again.model().scenario(sheet, "Рост").unwrap();
    assert_eq!(own.comment, "Обновлён");
    assert_eq!(own.cells[0], (Cell::new(2, 0), Value::Number(7.)));
    assert_eq!(
        again.model().scenario(sheet, "Base").unwrap().comment,
        "План 4"
    );
    let show = again.model().show_scenario(sheet, "Рост").unwrap();
    again.commit(show).unwrap();
    assert_eq!(again.model().book.value(key("C3")), Value::Number(73.5));
    assert_eq!(again.model().book.value(key("C5")), Value::text("Февраль"));
    assert_eq!(
        open(&initial).1.model().book.value(key("C2")),
        Value::Number(6.)
    );
}

#[test]
fn an_out_of_bounds_scenario_cannot_silently_disappear() {
    let (file, book) = XlsxFile::blank(Default::default()).unwrap();
    let mut session = SheetsSession::new(book);
    let sheet = session.model().first_sheet().unwrap();
    let place = (sheet, Range::cell(Cell::new(0, 256)));
    let edit = session
        .model()
        .set_scenario(place, "Вне XLS", Some(vec![Value::Number(12.)]), None)
        .unwrap();
    session.commit(edit).unwrap();
    assert_eq!(
        export(&file, session.model()).unwrap_err(),
        ro_xls::XlsError::Scenario
    );
    assert_eq!(session.model().scenarios(sheet).len(), 1);
}
