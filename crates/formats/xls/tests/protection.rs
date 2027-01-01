//! В бланке XLS можно менять только открытые ячейки, в том числе после повторного экспорта.

use ro_calc::{Cell, CellKey, Value};
use ro_codecs::Limits;
use ro_i18n::Language;
use ro_ledger::Ledger;
use ro_sheets::{Algorithm, Lock, Owner, Selection, SheetProtection, SheetRight, SheetsSession};
use ro_xlsx::XlsxFile;

fn form(lock: Option<Lock>) -> Ledger {
    let (file, book) = XlsxFile::blank(Default::default()).unwrap();
    let mut session = SheetsSession::new(book);
    let sheet = session.model().first_sheet().unwrap();
    let key = |addr| CellKey::new(sheet, Cell::parse(addr).unwrap());
    for (addr, input) in [("A1", "4"), ("B1", "=A1*2"), ("C1", "Заявка")] {
        let edit = session
            .model()
            .enter(key(addr), input, Language::English)
            .unwrap();
        session.commit(edit).unwrap();
    }
    for (addr, open, hide) in [
        ("A1", true, false),
        ("A2", true, false),
        ("B1", false, true),
    ] {
        let sel = Selection::cell(key(addr));
        let edit = session
            .model()
            .restyle(&sel, |format| {
                format.is_locked = !open;
                format.hides_formula = hide;
            })
            .unwrap();
        session.commit(edit).unwrap();
    }
    let mut rights = SheetProtection::usual_rights();
    rights.extend([SheetRight::Filter, SheetRight::Sort, SheetRight::FormatRows]);
    let edit = session
        .model()
        .protect_sheet(
            sheet,
            SheetProtection {
                rights,
                lock: lock.clone(),
            },
        )
        .unwrap();
    session.commit(edit).unwrap();
    let edit = session.model().protect_structure(lock).unwrap();
    session.commit(edit).unwrap();
    let bytes = file.write(session.model()).unwrap();
    ro_ledger::read(bytes, &Limits::default(), Default::default()).unwrap()
}

fn roundtrip(ledger: &Ledger) -> (XlsxFile, SheetsSession) {
    let limits = Limits::default();
    let (bytes, notes) = ro_xls::write(ledger, None, Language::English, &limits).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    let root = ro_compound::open(&bytes, &limits).unwrap();
    let read = ro_xls::read(&root, &[]).unwrap();
    assert!(read.notices.is_empty(), "{:?}", read.notices);
    let (file, book) = ro_ledger::open(&read.ledger, &limits, Default::default()).unwrap();
    (file, SheetsSession::new(book))
}

#[test]
fn locks_and_input_cells_survive_two_exports() {
    let short = Lock {
        owner: Owner::Excel,
        algorithm: Algorithm::Short,
        salt: vec![],
        spins: 0,
        hash: vec![0xab, 0xcd],
    };
    for lock in [None, Some(short)] {
        let (file, mut session) = roundtrip(&form(lock.clone()));
        let sheet = session.model().first_sheet().unwrap();
        let key = |addr| CellKey::new(sheet, Cell::parse(addr).unwrap());
        let check = |session: &SheetsSession| {
            let model = session.model();
            assert!(model.is_locked(key("C1")));
            assert!(model.is_locked(key("C2")));
            assert!(model.hides_formula(key("B1")));
            assert!(!model.is_locked(key("A1")));
            assert!(!model.is_locked(key("A2")));
            assert!(model.is_allowed(sheet, SheetRight::Filter));
            assert!(model.is_allowed(sheet, SheetRight::Sort));
            assert!(model.is_allowed(sheet, SheetRight::FormatRows));
            assert!(!model.is_allowed(sheet, SheetRight::InsertColumns));
            assert!(model.add_sheet(Some("Extra"), None).is_err());
            assert_eq!(model.protection(sheet).unwrap().lock, lock);
            assert_eq!(model.protection.as_ref().unwrap().lock, lock);
        };
        check(&session);
        let edit = session.model().set_value(key("B1"), Value::Number(12.));
        assert!(session.commit(edit).is_err());
        let edit = session.model().set_value(key("A1"), Value::Number(11.));
        session.commit(edit).unwrap();
        assert_eq!(session.model().book.value(key("B1")), Value::Number(22.));
        assert!(session.undo());
        assert_eq!(session.model().book.value(key("B1")), Value::Number(8.));
        assert!(session.redo());
        let copy = file.write(session.model()).unwrap();
        let ledger = ro_ledger::read(copy, &Limits::default(), Default::default()).unwrap();
        let (_, again) = roundtrip(&ledger);
        check(&again);
        assert_eq!(again.model().book.value(key("C1")), Value::text("Заявка"));
        assert_eq!(again.model().book.value(key("B1")), Value::Number(22.));
    }
}

#[test]
fn incompatible_lock_stops_the_export() {
    let lock = Lock {
        owner: Owner::Excel,
        algorithm: Algorithm::Sha512,
        spins: 10,
        salt: vec![3; 16],
        hash: vec![0xab; 64],
    };
    let ledger = form(Some(lock));
    let result = ro_xls::write(&ledger, None, Language::English, &Limits::default());
    assert_eq!(result.unwrap_err(), ro_xls::XlsError::Protection);
}

#[test]
fn very_hidden_sheet_stays_out_of_the_unhide_menu_after_two_exports() {
    use ro_sheets::SheetVisibility;
    let mut ledger = form(None);
    let mut other = ledger.sheets[0].clone();
    other.name = "Other".into();
    other.visibility = SheetVisibility::VeryHidden;
    ledger.sheets.push(other);
    let limits = Limits::default();
    for _ in 0..2 {
        let (file, session) = roundtrip(&ledger);
        let copy = file.write(session.model()).unwrap();
        ledger = ro_ledger::read(copy, &limits, Default::default()).unwrap();
        assert_eq!(ledger.sheets[1].visibility, SheetVisibility::VeryHidden);
        assert!(ledger.sheets[1].extras.protection.is_some());
    }
}
