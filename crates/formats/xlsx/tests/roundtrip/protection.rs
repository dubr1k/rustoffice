use ro_calc::Value;
use ro_i18n::Language;
use ro_sheets::{BookProtection, EditError, Lock, Owner, Selection, SheetProtection, SheetRight};

use crate::support::{Opened, Parts, open, part};

fn protect(opened: &mut Opened, rights: &[SheetRight], lock: Option<Lock>) {
    let book = opened.session.model();
    let sheet = book.first_sheet().unwrap();
    let mut protection = SheetProtection {
        rights: SheetProtection::usual_rights(),
        lock,
    };
    protection.rights.extend(rights);
    let edit = book.protect_sheet(sheet, protection).unwrap();
    opened.session.commit(edit).unwrap();
}

fn type_in(opened: &mut Opened, address: &str, text: &str) -> Result<(), EditError> {
    let key = opened.key(address);
    let edit = opened.session.model().enter(key, text, Language::Russian)?;
    opened.session.commit(edit).map(|_| ())
}

#[test]
fn a_protected_sheet_changes_only_open_cells() {
    let mut opened = open(Parts::default());
    let selection = Selection::cell(opened.key("Данные!H2"));
    let edit = opened
        .session
        .model()
        .restyle(&selection, |format| format.is_locked = false);
    opened.session.commit(edit.unwrap()).unwrap();
    let lock = Lock::new(Owner::Excel, "ключ", &[3; 16]);
    protect(&mut opened, &[SheetRight::FormatColumns], Some(lock));

    let error = type_in(&mut opened, "Данные!H1", "1").unwrap_err();
    assert!(matches!(error, EditError::Protected(_)));
    type_in(&mut opened, "Данные!H2", "19.12.2026").unwrap();
    // Оформление и закрытость ячейки менять нельзя, даже открытой.
    for change in [
        (|format| format.bold = true) as fn(&mut ro_sheets::CellFormat),
        |format| format.is_locked = true,
    ] {
        let edit = opened.session.model().restyle(&selection, change).unwrap();
        assert!(opened.session.commit(edit).is_err());
    }

    let (package, mut again) = opened.save();
    let xml = part(&package, "xl/worksheets/sheet1.xml");
    assert!(
        xml.contains("scenarios=\"1\" formatColumns=\"0\"/>"),
        "{xml}"
    );
    assert!(part(&package, "xl/styles.xml").contains("<protection locked=\"0\" hidden=\"0\"/>"));
    let sheet = again.session.model().first_sheet().unwrap();
    let wrong = again.session.model().unprotect_sheet(sheet, "Ключ");
    assert_eq!(wrong.unwrap_err(), EditError::WrongPassword);
    let edit = again
        .session
        .model()
        .unprotect_sheet(sheet, "ключ")
        .unwrap();
    again.session.commit(edit).unwrap();
    type_in(&mut again, "Данные!H1", "1").unwrap();
    let (package, last) = again.save();
    assert!(!part(&package, "xl/worksheets/sheet1.xml").contains("sheetProtection"));
    assert_eq!(last.value("Данные!H1"), Value::Number(1.0));
}

#[test]
fn a_list_of_operations_may_lift_the_protection_first() {
    let mut opened = open(Parts::default());
    protect(&mut opened, &[], None);
    let book = opened.session.model();
    let sheet = book.first_sheet().unwrap();
    let mut edit = book.unprotect_sheet(sheet, "").unwrap();
    let typed = book.enter(opened.key("Данные!H1"), "1", Language::Russian);
    edit.operations.extend(typed.unwrap().operations);
    opened.session.commit(edit).unwrap();
    assert_eq!(opened.value("Данные!H1"), Value::Number(1.0));
}

#[test]
fn a_protected_structure_keeps_the_list_of_sheets() {
    let mut opened = open(Parts::default());
    let edit = opened.session.model().protect_structure(None).unwrap();
    opened.session.commit(edit).unwrap();
    let (package, again) = opened.save();
    let main = part(&package, "xl/workbook.xml");
    assert!(
        main.contains("<workbookProtection lockStructure=\"1\"/>"),
        "{main}"
    );
    let book = again.session.model();
    assert_eq!(book.protection, Some(BookProtection::default()));
    assert!(matches!(
        book.add_sheet(None, None),
        Err(EditError::Locked(_))
    ));
}
