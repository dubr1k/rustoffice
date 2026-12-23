use ro_calc::syntax::StructureEdit;
use ro_calc::{Cell, Value};

use crate::support::{Parts, open, part};

#[test]
fn scenarios_are_written_read_and_shown() {
    let mut opened = open(Parts::default());
    let key = opened.key("Данные!H2");
    let place = (key.sheet, ro_calc::Range::parse("H2:H3").unwrap());
    let values = Some(vec![Value::Number(5.5), Value::text("да & нет")]);
    let book = opened.session.model();
    let edit = book.set_scenario(place, "Рост", values, Some("черновик"));
    opened.session.commit(edit.unwrap()).unwrap();

    let (package, mut again) = opened.save();
    let xml = part(&package, "xl/worksheets/sheet1.xml");
    assert!(xml.contains("<inputCells r=\"H2\" val=\"5.5\"/>"), "{xml}");
    let sheet = again.session.model().first_sheet().unwrap();
    let own = again
        .session
        .model()
        .scenario(sheet, "рост")
        .unwrap()
        .clone();
    assert_eq!((own.cells.len(), own.comment.as_str()), (2, "черновик"));
    assert!(own.is_locked);

    let edit = again.session.model().show_scenario(sheet, "Рост").unwrap();
    again.session.commit(edit).unwrap();
    assert_eq!(again.session.model().book.value(key), Value::Number(5.5));

    // Вставка строки двигает ячейки сценария.
    let insert = StructureEdit::InsertRows { at: 0, count: 1 };
    let edit = again.session.model().edit_structure(sheet, insert).unwrap();
    again.session.commit(edit).unwrap();
    let (_, mut again) = again.save();
    let own = again.session.model().scenario(sheet, "Рост").unwrap();
    assert_eq!(own.cells[0].0, Cell::parse("H3").unwrap());

    let edit = again
        .session
        .model()
        .remove_scenario(sheet, "Рост")
        .unwrap();
    again.session.commit(edit).unwrap();
    let (package, _) = again.save();
    assert!(!part(&package, "xl/worksheets/sheet1.xml").contains("scenario"));
}
