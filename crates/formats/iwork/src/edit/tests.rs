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

#[test]
fn a_numbers_table_takes_new_values() {
    let document = message(|own| own.bytes(1, &link(2)));
    let sheet = message(|own| {
        own.bytes(1, b"Sheet");
        own.bytes(2, &link(3));
    });
    let info = message(|own| {
        own.bytes(1, &[]);
        own.bytes(2, &link(4));
    });
    let tiles = message(|own| {
        own.bytes(1, &message(|own| own.bytes(2, &link(5))));
        own.number(2, 256);
    });
    let store = message(|own| {
        own.bytes(3, &tiles);
        own.bytes(4, &link(6));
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
    let (_, original, content) = open(&[
        (1, ids::DOCUMENT, document),
        (2, ids::SHEET, sheet),
        (3, ids::TABLE_INFO, info),
        (4, ids::TABLE_MODEL, model),
        (5, ids::TILE, Vec::new()),
        (6, ids::DATA_LIST, strings),
    ]);
    let Content::Book(before) = content else {
        panic!("это таблица Numbers");
    };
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
