//! Таблица в тексте открывается книгой и возвращается в текст без потерь.
//! Книга OpenDocument открывается так же.

use ro_calc::{Cell, CellKey, Value};
use ro_documents::{Charset, Foreign, OpenDocument, OpenOptions, TableOptions};
use ro_i18n::Language;

const TEXT: &str = "Код;Дата;Сумма;Заметка\r\n007;2026-12-22;1250,50;\"a; \"\"b\"\"\"\r\n1234567890123456;01.02.2026;-3;=1+1\r\n";

fn options() -> OpenOptions {
    let mut options = OpenOptions::default();
    options.environment.language = Language::Russian;
    options
}

fn open(bytes: &[u8], options: &OpenOptions) -> OpenDocument {
    OpenDocument::open_named(bytes, "CSV", options).unwrap()
}

fn value(document: &OpenDocument, row: u32, column: u32) -> Value {
    let OpenDocument::Sheets(opened) = document else {
        panic!("ожидалась книга");
    };
    let book = opened.session.model();
    let sheet = book.first_sheet().unwrap();
    book.book.value(CellKey::new(sheet, Cell::new(row, column)))
}

#[test]
fn values_survive_the_round_trip() {
    let narrow = Charset::by_name("windows-1251").unwrap();
    for bytes in [TEXT.as_bytes().to_vec(), narrow.encode(TEXT).0] {
        let document = open(&bytes, &options());
        assert!(document.origin().is_some() && !document.is_dirty());
        assert_eq!(value(&document, 1, 0), Value::text("007"));
        assert_eq!(value(&document, 1, 2), Value::Number(1250.5));
        assert_eq!(value(&document, 1, 3), Value::text("a; \"b\""));
        assert_eq!(value(&document, 2, 0), Value::text("1234567890123456"));
        assert_eq!(value(&document, 2, 3), Value::text("=1+1"));
        let OpenDocument::Sheets(opened) = &document else {
            panic!("ожидалась книга");
        };
        let book = opened.session.model();
        let sheet = book.first_sheet().unwrap();
        let written = ro_delimited::write(book, sheet, ';', Language::Russian).unwrap();
        assert_eq!(written.bytes, [b"\xEF\xBB\xBF", TEXT.as_bytes()].concat());
        assert!(!written.has_formulas);
        // Книга Office записывается и читается с теми же значениями.
        let again = OpenDocument::open(document.write().unwrap(), &options()).unwrap();
        assert!(again.origin().is_none());
        assert_eq!(value(&again, 1, 0), Value::text("007"));
        assert_eq!(value(&again, 1, 2), Value::Number(1250.5));
    }
}

#[test]
fn csv_directive_like_values_survive_export() {
    let mut options = options();
    options.table.delimiter = Some(',');
    for (input, expected) in [
        (
            "\"sep=;\"\r\nданные\r\n",
            vec![(0, 0, "sep=;"), (1, 0, "данные")],
        ),
        ("\"sep=\",\r\nx,y\r\n", vec![(0, 0, "sep="), (1, 1, "y")]),
    ] {
        let document = open(input.as_bytes(), &options);
        let OpenDocument::Sheets(opened) = &document else {
            panic!("ожидалась книга")
        };
        let book = opened.session.model();
        let written =
            ro_delimited::write(book, book.first_sheet().unwrap(), ',', Language::Russian).unwrap();
        let again = open(&written.bytes, &options);
        for (row, column, expected) in expected {
            assert_eq!(value(&document, row, column), Value::text(expected));
            assert_eq!(value(&again, row, column), Value::text(expected));
        }
    }
}

#[test]
fn csv_directive_accepts_cr_line_endings() {
    let document = open(b"sep=|\ra|b\r1|2\r", &options());
    assert_eq!(value(&document, 0, 0), Value::text("a"));
    assert_eq!(value(&document, 0, 1), Value::text("b"));
}

#[test]
fn reading_can_be_changed() {
    let mut options = options();
    options.table = TableOptions {
        delimiter: Some('|'),
        is_text: true,
        ..TableOptions::default()
    };
    let document = open(b"1|2,5\n", &options);
    assert_eq!(value(&document, 0, 0), Value::text("1"));
    assert_eq!(value(&document, 0, 1), Value::text("2,5"));
    // Без расширения это обычный текст.
    let plain = OpenDocument::open(TEXT.as_bytes(), &options).unwrap();
    assert!(matches!(plain, OpenDocument::Markdown(_)));
}

#[test]
fn a_libreoffice_workbook_becomes_an_ordinary_one() {
    let bytes = include_bytes!("../../../fixtures/families/book.ods");
    let options = OpenOptions::default();
    let document = OpenDocument::open_named(bytes.as_slice(), "ods", &options).unwrap();
    assert_eq!(document.origin().unwrap().format, Foreign::Ods);
    becomes_ordinary(&document);
}

#[test]
fn an_old_excel_workbook_becomes_an_ordinary_one() {
    let bytes = include_bytes!("../../../fixtures/families/book.xls");
    // Расширение не нужно: вид книги виден внутри контейнера.
    let document = OpenDocument::open(bytes.as_slice(), &OpenOptions::default()).unwrap();
    assert_eq!(document.origin().unwrap().format, Foreign::Xls);
    becomes_ordinary(&document);
}

fn becomes_ordinary(document: &OpenDocument) {
    let options = OpenOptions::default();
    let again = OpenDocument::open(document.write().unwrap(), &options).unwrap();
    let (OpenDocument::Sheets(own), OpenDocument::Sheets(again)) = (document, &again) else {
        panic!("ожидалась книга");
    };
    let (own, again) = (own.session.model(), again.session.model());
    let (first, second) = (&own.book.sheets()[0], &again.book.sheets()[0]);
    assert_eq!(first.name, second.name);
    assert!(
        own.book
            .sheets()
            .iter()
            .any(|sheet| sheet.extent() != Cell::default())
    );
}
