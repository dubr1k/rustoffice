use ro_calc::{Cell, Range, Value};
use ro_sheets::{ColumnTotal, Selection, SheetTable, SheetsTransaction, TableEdit, TotalKind};

use crate::support::{Opened, Parts, open, part};

const PART: &str = "xl/tables/table1.xml";

fn commit(opened: &mut Opened, edit: Result<SheetsTransaction, ro_sheets::EditError>) {
    opened.session.commit(edit.unwrap()).unwrap();
}

fn create(opened: &mut Opened) {
    let book = opened.session.model();
    let selection = Selection {
        sheet: book.first_sheet().unwrap(),
        active: Cell::default(),
        anchor: Cell::default(),
    };
    let edit = book.add_table(&selection, Some("Продажи"), Some(true), None);
    commit(opened, edit);
}

fn edit(opened: &mut Opened, name: &str, edit: &TableEdit) {
    let edit = opened.session.model().edit_table(name, edit);
    commit(opened, edit);
}

fn table(opened: &Opened, name: &str) -> SheetTable {
    opened.session.model().table(name).expect("таблица есть")
}

#[test]
fn a_table_is_created_changed_and_removed() {
    let mut opened = open(Parts::default());
    create(&mut opened);
    opened.enter("Итоги!C1", "=SUM(Продажи[Цена])");
    edit(&mut opened, "Продажи", &TableEdit::Totals(true));
    let (package, mut again) = opened.save();
    let xml = part(&package, PART);
    assert!(xml.contains("totalsRowFunction=\"sum\""), "{xml}");
    assert!(xml.contains("<autoFilter ref=\"A1:B2\"/>"), "{xml}");
    let sheet = part(&package, "xl/worksheets/sheet1.xml");
    assert!(sheet.contains("<tableParts count=\"1\">"), "{sheet}");
    let own = table(&again, "Продажи");
    assert_eq!(own.table.range, Range::parse("A1:B3").unwrap());
    let total = again.session.model().column_total(&own.table, 1);
    assert_eq!(total, ColumnTotal::Kind(TotalKind::Sum));

    // Имя столбца в таблице и в формулах следует за ячейкой заголовка.
    again.enter("Данные!B1", "Сумма");
    edit(&mut again, "Продажи", &TableEdit::Rename("Заказы".into()));
    let (package, mut third) = again.save();
    let xml = part(&package, PART);
    assert!(xml.contains("displayName=\"Заказы\""), "{xml}");
    assert!(xml.contains("name=\"Сумма\""), "{xml}");
    assert_eq!(third.value("Итоги!C1"), Value::Number(12.5));

    edit(&mut third, "Заказы", &TableEdit::ToRange);
    let (package, last) = third.save();
    assert!(!package.contains(PART));
    let sheet = part(&package, "xl/worksheets/sheet1.xml");
    assert!(!sheet.contains("tableParts"), "{sheet}");
    assert_eq!(last.value("Итоги!C1"), Value::Number(12.5));
}

#[test]
fn undo_returns_the_table_and_its_references() {
    let mut opened = open(Parts::default());
    create(&mut opened);
    opened.enter("Итоги!C1", "=SUM(Продажи[Цена])");
    let before = table(&opened, "Продажи");
    edit(&mut opened, "Продажи", &TableEdit::ToRange);
    assert!(opened.session.model().table("Продажи").is_none());
    assert!(opened.session.undo());
    assert_eq!(table(&opened, "Продажи"), before);
    assert_eq!(opened.value("Итоги!C1"), Value::Number(12.5));
}
