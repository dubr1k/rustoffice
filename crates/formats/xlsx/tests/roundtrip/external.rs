use ro_calc::{Cell, CellKey, Range, Value};
use ro_sheets::{ConnectionKind, SourceBook, Workbook};

use crate::support::{Parts, open, part};

const PART: &str = "xl/externalLinks/externalLink1.xml";

fn source(value: f64) -> (SourceBook, ro_calc::SheetId) {
    let mut book = Workbook::with_sheet("Курсы & даты").unwrap();
    let sheet = book.book.sheets()[0].id;
    let key = CellKey::new(sheet, Cell::new(0, 0));
    book.book.set_value(key, Value::Number(value)).unwrap();
    (SourceBook::new("/data/Курсы.xlsx", book), sheet)
}

#[test]
fn linked_values_are_saved_updated_and_broken() {
    let mut opened = open(Parts::default());
    let (first, sheet) = source(80.0);
    let place = opened.key("Данные!D5");
    let range = Range::new(Cell::new(0, 0), Cell::new(1, 0));
    let model = opened.session.model();
    let edit = model.import_cells(place, &first, (sheet, range), true);
    opened.session.commit(edit.unwrap()).unwrap();
    let (package, mut again) = opened.save();
    assert!(part(&package, PART).contains("<v>80</v>"));
    let sheet = part(&package, "xl/worksheets/sheet1.xml");
    assert!(sheet.contains("'[1]Курсы &amp; даты'!A1"), "{sheet}");
    assert_eq!(again.value("Данные!D5"), Value::Number(80.0));
    let link = &again.session.model().book.links()[0];
    assert_eq!(link.location(), "/data/Курсы.xlsx");

    let (second, _) = source(90.0);
    let edit = again.session.model().update_link(0, &second, false);
    again.session.commit(edit.unwrap()).unwrap();
    assert_eq!(again.value("Данные!D5"), Value::Number(90.0));
    let (package, mut last) = again.save();
    assert!(part(&package, PART).contains("<v>90</v>"));

    let edit = last.session.model().break_link(0);
    last.session.commit(edit.unwrap()).unwrap();
    let (package, plain) = last.save();
    assert!(!package.contains(PART));
    assert!(!part(&package, "xl/workbook.xml").contains("externalReference"));
    assert_eq!(plain.value("Данные!D5"), Value::Number(90.0));
}

#[test]
fn connections_are_shown_without_passwords() {
    let mut parts = Parts::default();
    let body = "<connections xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\">\
        <connection id=\"1\" name=\"Склад\" type=\"5\" refreshOnLoad=\"1\">\
        <dbPr connection=\"Provider=SQLOLEDB;Password=tiger;Data Source=db\" command=\"SELECT 1\"/>\
        </connection></connections>";
    parts.extra = vec![(
        "connections.xml",
        "spreadsheetml.connections",
        "connections",
        body.to_owned(),
    )];
    let opened = open(parts);
    let known = &opened.session.model().sources.connections[0];
    assert_eq!(known.kind, ConnectionKind::OleDb);
    assert_eq!(
        known.source,
        "Provider=SQLOLEDB;Password=***;Data Source=db"
    );
    assert!(known.refreshes_on_open);
}
