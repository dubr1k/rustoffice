//! Маленькие документы, собранные из объектов: правка и повторное чтение.

use std::sync::Arc;

use ro_calc::{Cell, Value};
use ro_codecs::Limits;
use ro_i18n::Language;
use ro_ledger::Entry;
use ro_manuscript::{Block, TextLook};

use crate::file::{Draft, sample};
use crate::{Content, Original, ids, read};

fn message(write: impl FnOnce(&mut Draft)) -> Vec<u8> {
    let mut output = Draft::default();
    write(&mut output);
    output.finish()
}

fn link(id: u64) -> Vec<u8> {
    message(|own| own.number(1, id))
}

fn open(objects: &[(u64, u32, Vec<u8>)]) -> (Arc<[u8]>, Original, Content) {
    let bytes: Arc<[u8]> = sample(objects).into();
    let limits = Limits::default();
    let original = Original::open(Arc::clone(&bytes), limits, Language::English).unwrap();
    let content = contents(&bytes);
    (bytes, original, content)
}

fn contents(bytes: &[u8]) -> Content {
    let read = read(bytes.into(), Limits::default(), Language::English).unwrap();
    assert!(!read.is_preview);
    read.content
}

fn texts(blocks: &[Block]) -> Vec<String> {
    let own = blocks.iter().map(|own| match own {
        Block::Paragraph(own) => own.text(),
        Block::Table(_) => panic!("таблиц здесь нет"),
    });
    own.collect()
}

#[test]
fn a_pages_document_takes_new_text() {
    let document = message(|own| own.bytes(4, &link(11)));
    let body = message(|own| {
        own.bytes(3, "Первый абзац\nВторой\nТретий".as_bytes());
        // Незнакомое поле документа должно пережить правку.
        own.number(10, 1);
    });
    let (_, original, content) = open(&[
        (10, ids::PAGES_DOCUMENT, document),
        (11, ids::STORAGES[0], body),
    ]);
    let Content::Text(before) = content else {
        panic!("это документ Pages");
    };
    assert_eq!(texts(&before.blocks), ["Первый абзац", "Второй", "Третий"]);
    let mut after = (*before).clone();
    let mut fresh = after.blocks[0].clone();
    if let Block::Paragraph(own) = &mut fresh {
        own.pieces.clear();
        own.push("Новый", &TextLook::default());
    }
    if let Block::Paragraph(own) = &mut after.blocks[0] {
        own.push(" с правкой", &TextLook::default());
    }
    after.blocks.remove(1);
    after.blocks.push(fresh);
    let (bytes, notices) = original.write_text(*before, &after).unwrap();
    assert!(!notices.is_empty());
    let Content::Text(read) = contents(&bytes) else {
        panic!("это документ Pages");
    };
    assert_eq!(texts(&read.blocks), texts(&after.blocks));
}

#[derive(Clone, Copy, PartialEq)]
enum Tables {
    Separate,
    SameSheet,
    SharedTile,
}

fn book(tables: Tables) -> (Original, Box<ro_ledger::Ledger>) {
    let document = message(|own| {
        own.bytes(1, &link(2));
        if tables != Tables::SameSheet {
            own.bytes(1, &link(7));
        }
    });
    let mut objects = vec![(1, ids::DOCUMENT, document)];
    for (id, name) in [(2, "Один"), (7, "Два")] {
        let sheet = message(|own| {
            own.bytes(1, name.as_bytes());
            own.bytes(2, &link(id + 1));
            if tables == Tables::SameSheet && id == 2 {
                own.bytes(2, &link(8));
            }
            own.number(100, 123);
        });
        let info = message(|own| {
            own.bytes(1, &[]);
            own.bytes(2, &link(id + 2));
        });
        let tile = if tables == Tables::SharedTile {
            5
        } else {
            id + 3
        };
        let tiles = message(|own| {
            own.bytes(1, &message(|own| own.bytes(2, &link(tile))));
            own.number(2, 256);
        });
        let store = message(|own| {
            own.bytes(3, &tiles);
            own.bytes(4, &link(id + 4));
        });
        let model = message(|own| {
            own.bytes(4, &store);
            own.number(6, 3);
            own.number(7, 2);
            own.bytes(8, b"Table");
        });
        let strings = message(|own| {
            own.number(1, 1);
            own.number(2, 1);
        });
        objects.extend([
            (id, ids::SHEET, sheet),
            (id + 1, ids::TABLE_INFO, info),
            (id + 2, ids::TABLE_MODEL, model),
            (id + 3, ids::TILE, Vec::new()),
            (id + 4, ids::DATA_LIST, strings),
        ]);
    }
    let (_, original, content) = open(&objects);
    let Content::Book(before) = content else {
        panic!("это таблица Numbers");
    };
    (original, before)
}

#[test]
fn a_numbers_table_takes_new_values() {
    let (original, before) = book(Tables::Separate);
    let mut after = (*before).clone();
    let values = [
        (Cell::new(0, 0), Value::text("Итого")),
        (Cell::new(2, 1), Value::Number(12.5)),
        (Cell::new(1, 1), Value::Bool(true)),
    ];
    for (cell, value) in &values {
        let entry = Entry {
            value: value.clone(),
            ..Entry::default()
        };
        after.sheets[0].cells.insert(*cell, entry);
    }
    let (bytes, _) = original.write_book(&before, &after).unwrap();
    let Content::Book(read) = contents(&bytes) else {
        panic!("это таблица Numbers");
    };
    for (cell, value) in &values {
        assert_eq!(read.sheets[0].cells[cell].value, *value);
    }
}

#[test]
fn a_numbers_sheet_keeps_visibility_and_unknown_fields() {
    use ro_sheets::SheetVisibility;
    let (original, before) = book(Tables::Separate);
    let mut after = (*before).clone();
    after.sheets[1].visibility = SheetVisibility::Hidden;
    let (bytes, _) = original.write_book(&before, &after).unwrap();
    let Content::Book(read) = contents(&bytes) else {
        panic!("это таблица Numbers");
    };
    assert_eq!(read.sheets[0].visibility, SheetVisibility::Visible);
    assert_eq!(read.sheets[1].visibility, SheetVisibility::Hidden);
    let copy = Original::open(bytes.into(), Limits::default(), Language::English).unwrap();
    for id in [2, 7] {
        let sheet = copy.file.get(Some(id), &[ids::SHEET]).unwrap();
        assert_eq!(sheet.number(100), Some(123));
    }
    let (bytes, _) = copy.write_book(&read, &before).unwrap();
    let Content::Book(read) = contents(&bytes) else {
        panic!("это таблица Numbers");
    };
    assert_eq!(read.sheets[1].visibility, SheetVisibility::Visible);
}

#[test]
fn numbers_refuses_partial_or_ambiguous_edits() {
    use ro_sheets::SheetVisibility;
    let (original, before) = book(Tables::Separate);
    let mut edited = (*before).clone();
    let entry = Entry {
        value: Value::text("Новая запись"),
        ..Entry::default()
    };
    edited.sheets[0]
        .cells
        .insert(Cell::new(0, 0), entry.clone());
    for cell in [Cell::new(0, 2), Cell::new(3, 0)] {
        let mut after = edited.clone();
        after.sheets[1].cells.insert(cell, entry.clone());
        assert_eq!(
            original.write_book(&before, &after).unwrap_err(),
            crate::IworkError::CellRange
        );
    }
    let mut after = edited.clone();
    after.sheets.remove(1);
    assert!(original.write_book(&before, &after).is_err());
    let mut after = edited.clone();
    after.sheets[0].name = "Новый лист вместо прежнего".into();
    assert!(original.write_book(&before, &after).is_err());
    let mut after = edited.clone();
    after.sheets.swap(0, 1);
    assert!(original.write_book(&before, &after).is_err());
    assert!(original.write_book(&after, &after).is_err());
    let (original, before) = book(Tables::SameSheet);
    let mut after = (*before).clone();
    after.sheets[1].visibility = SheetVisibility::Hidden;
    assert!(original.write_book(&before, &after).is_err());
}

#[test]
fn shared_cell_storage_cannot_change_another_sheet() {
    let (original, before) = book(Tables::SharedTile);
    let mut after = (*before).clone();
    after.sheets[0].cells.insert(
        Cell::new(0, 0),
        Entry {
            value: Value::Number(12.),
            ..Entry::default()
        },
    );
    assert_eq!(
        original.write_book(&before, &after).unwrap_err(),
        crate::IworkError::Unverified
    );
}

mod keynote;

#[test]
fn numbers_refuses_loss_of_protection_in_a_mixed_edit() {
    let (original, before) = book(Tables::Separate);
    let mut after = (*before).clone();
    after.sheets[0].cells.insert(
        Cell::new(0, 0),
        Entry {
            value: Value::Number(12.),
            ..Entry::default()
        },
    );
    after.sheets[1].extras.protection = Some(ro_sheets::SheetProtection {
        lock: None,
        rights: ro_sheets::SheetProtection::usual_rights(),
    });
    assert!(matches!(
        original.write_book(&before, &after),
        Err(crate::IworkError::UnsupportedEdit)
    ));
}

#[test]
fn a_pages_copy_cannot_drop_a_table_while_saving_the_text_edit() {
    let document = message(|own| own.bytes(4, &link(11)));
    let body = message(|own| own.bytes(3, "Первый абзац".as_bytes()));
    let (_, original, content) = open(&[
        (10, ids::PAGES_DOCUMENT, document),
        (11, ids::STORAGES[0], body),
    ]);
    let Content::Text(before) = content else {
        panic!()
    };
    let mut after = (*before).clone();
    let Block::Paragraph(own) = &mut after.blocks[0] else {
        panic!()
    };
    own.push(" с правкой", &TextLook::default());
    after.blocks.push(Block::Table(ro_manuscript::Table {
        widths: vec![1800],
        rows: vec![ro_manuscript::Row {
            cells: vec![ro_manuscript::Cell {
                columns: 1,
                blocks: after.blocks.clone(),
                ..Default::default()
            }],
            ..Default::default()
        }],
        ..Default::default()
    }));
    assert!(matches!(
        original.write_text(*before.clone(), &after),
        Err(crate::IworkError::Structure)
    ));
    after.blocks.pop();
    let (bytes, _) = original.write_text(*before, &after).unwrap();
    let Content::Text(read) = contents(&bytes) else {
        panic!()
    };
    assert_eq!(texts(&read.blocks), ["Первый абзац с правкой"]);
}
