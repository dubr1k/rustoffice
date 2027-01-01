//! Документ записывается в DOC и читается обратно таким же.

use std::sync::Arc;

use ro_codecs::Limits;
use ro_manuscript::{
    Bands, Block, Break, Cell, Comment, Edge, Line, List, Manuscript, Merge, Note, NoteKind,
    Paragraph, ParagraphLook, Picture, Piece, Place, Revision, RevisionKind, Row, Section, Start,
    Stroke, Tab, TabAlign, Table, TextLook, Wrap,
};

fn plain(text: &str) -> Piece {
    Piece::Text(text.to_owned(), TextLook::default())
}

fn line(text: &str) -> Block {
    block(vec![plain(text)])
}

fn block(pieces: Vec<Piece>) -> Block {
    Block::Paragraph(Paragraph {
        pieces,
        ..Paragraph::default()
    })
}

fn picture(place: Place) -> Picture {
    let mut data = b"\x89PNG\r\n\x1a\n".to_vec();
    data.extend([7; 90]);
    Picture {
        data: Arc::from(data),
        extension: "png",
        width: 2000,
        height: 1000,
        crop: [0; 4],
        description: "Схема".to_owned(),
        place,
    }
}

fn read(document: &Manuscript) -> Manuscript {
    let limits = Limits::default();
    let (bytes, notices) = ro_doc::write(document, None, &limits).unwrap();
    assert!(notices.is_empty());
    let root = ro_compound::open(&bytes, &limits).unwrap();
    ro_doc::read(&root, &[]).unwrap().manuscript
}

fn paragraph(block: &Block) -> &Paragraph {
    match block {
        Block::Paragraph(own) => own,
        Block::Table(_) => panic!("ожидался абзац"),
    }
}

#[test]
fn import_notifies_when_a_field_is_replaced_with_its_result() {
    let mut document = Manuscript::standard();
    document.blocks = vec![block(vec![Piece::Field(
        "PLACEHOLDER".to_owned(),
        vec![plain("Видимый текст")],
    )])];
    let limits = Limits::default();
    let (bytes, _) = ro_doc::write(&document, None, &limits).unwrap();
    let mut root = ro_compound::open(&bytes, &limits).unwrap();
    // У синтетического поля нет ни адреса, ни аргументов. Длины совпадают.
    let mut stream = root.stream("WordDocument").unwrap().to_vec();
    let units = |text: &str| {
        text.encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>()
    };
    let keyword = units("PLACEHOLDER");
    let start = stream
        .windows(keyword.len())
        .position(|window| window == keyword)
        .unwrap();
    stream[start..start + keyword.len()].copy_from_slice(&units("INCLUDETEXT"));
    root.set_stream("WordDocument", stream);
    let opened = ro_doc::read(&root, &[]).unwrap();
    assert_eq!(opened.notices.len(), 1);
    assert_eq!(
        paragraph(&opened.manuscript.blocks[0]).pieces,
        [plain("Видимый текст")]
    );
    let saved = read(&opened.manuscript);
    assert_eq!(saved.texts(), document.texts());
}

#[test]
fn inactive_external_fields_keep_the_shown_text_and_local_fields_keep_their_code() {
    let mut document = Manuscript::standard();
    let result = Piece::Text(
        "Итог".to_owned(),
        TextLook {
            bold: Some(true),
            ..TextLook::default()
        },
    );
    document.blocks = vec![block(vec![
        Piece::Field("INCLUDETEXT".to_owned(), vec![result.clone()]),
        plain(" • "),
        Piece::Field("PAGE\t\\* ARABIC".to_owned(), vec![plain("1")]),
    ])];
    let limits = Limits::default();
    let (bytes, notices) = ro_doc::write(&document, None, &limits).unwrap();
    assert_eq!(notices.len(), 1);
    let root = ro_compound::open(&bytes, &limits).unwrap();
    let again = ro_doc::read(&root, &[]).unwrap();
    assert!(again.notices.is_empty());
    let pieces = &paragraph(&again.manuscript.blocks[0]).pieces;
    assert_eq!(
        pieces,
        &[
            result,
            plain(" • "),
            Piece::Field("PAGE \\* ARABIC".to_owned(), vec![plain("1")])
        ]
    );
}

#[test]
fn editing_text_in_a_wide_table_preserves_padding_in_neighbouring_cells() {
    let cells = (0..32)
        .map(|i| Cell {
            columns: 1,
            margins: [Some(30), Some(i), None, Some(0)],
            blocks: vec![line("Расчёт")],
            ..Cell::default()
        })
        .collect();
    let mut document = Manuscript::standard();
    document.blocks = vec![
        Block::Table(Table {
            widths: vec![300; 32],
            rows: vec![Row {
                cells,
                ..Row::default()
            }],
            margins: Some([10, 108, 20, 108]),
            ..Table::default()
        }),
        line("Конец"),
    ];
    let mut opened = read(&document);
    let Block::Table(table) = &mut opened.blocks[0] else {
        panic!()
    };
    table.rows[0].cells[12].blocks = vec![line("Готово")];
    let again = read(&opened);
    let Block::Table(table) = &again.blocks[0] else {
        panic!()
    };
    for (index, cell) in table.rows[0].cells.iter().enumerate() {
        assert_eq!(table.cell_margins(cell), [30, index as i32, 20, 0]);
        assert_eq!(
            paragraph(&cell.blocks[0]).text(),
            if index == 12 {
                "Готово"
            } else {
                "Расчёт"
            }
        );
    }
}

#[test]
fn styles_and_direct_looks_survive() {
    let look = TextLook {
        bold: Some(true),
        half_points: Some(31),
        font: Some("Georgia".to_owned()),
        color: Some([0x12, 0x34, 0x56]),
        language: Some("ru-RU".to_owned()),
        revision: Some(Revision {
            kind: RevisionKind::Inserted,
            author: "Рецензент".to_owned(),
            date: "2026-12-22T09:41:00Z".to_owned(),
        }),
        ..TextLook::default()
    };
    let own = ParagraphLook {
        start: Some(567),
        first: Some(-283),
        tabs: vec![Tab {
            place: 4000,
            align: TabAlign::End,
            leader: Line::None,
        }],
        list: Some((0, 1)),
        ..ParagraphLook::default()
    };
    let mut document = Manuscript::standard();
    document.lists = vec![List::simple(true)];
    document.blocks = vec![
        Block::Paragraph(Paragraph {
            style: Some("Heading1".to_owned()),
            pieces: vec![plain("Глава")],
            ..Paragraph::default()
        }),
        Block::Paragraph(Paragraph {
            look: own.clone(),
            pieces: vec![Piece::Text(
                "Текст\tи\u{2011}дефис".to_owned(),
                look.clone(),
            )],
            ..Paragraph::default()
        }),
    ];
    let again = read(&document);
    let [head, body] = again.blocks.as_slice() else {
        panic!("ожидались два абзаца");
    };
    assert_eq!(again.heading(paragraph(head)), Some(1));
    let first = &TextLook::default();
    let sizes = again.text_look(paragraph(head), first).half_points;
    assert_eq!(sizes, Some(36));
    let body = paragraph(body);
    assert_eq!(body.look, own);
    assert_eq!(
        body.pieces,
        [Piece::Text("Текст\tи\u{2011}дефис".to_owned(), look)]
    );
    assert_eq!(again.lists, document.lists);
}

#[test]
fn notes_comments_fields_and_bookmarks_keep_their_places() {
    let mut document = Manuscript::standard();
    document.blocks = vec![block(vec![
        Piece::BookmarkStart("место".to_owned()),
        plain("Начало"),
        Piece::BookmarkEnd("место".to_owned()),
        Piece::Note(0, TextLook::default()),
        Piece::CommentStart(0),
        plain("спорное"),
        Piece::CommentEnd(0),
        Piece::Break(Break::Line),
        Piece::Field("PAGE".to_owned(), vec![plain("1")]),
        Piece::Link("https://example.com/".to_owned(), vec![plain("ссылка")]),
        Piece::Note(1, TextLook::default()),
    ])];
    document.notes = vec![
        Note {
            kind: NoteKind::Footnote,
            blocks: vec![line("Внизу страницы")],
        },
        Note {
            kind: NoteKind::Endnote,
            blocks: vec![line("В конце")],
        },
    ];
    document.comments = vec![Comment {
        author: "Автор".to_owned(),
        initials: "А".to_owned(),
        date: "2026-12-22T09:41:00Z".to_owned(),
        blocks: vec![line("Проверить")],
    }];
    let again = read(&document);
    assert_eq!(
        paragraph(&again.blocks[0]).pieces,
        paragraph(&document.blocks[0]).pieces
    );
    assert_eq!(again.comments, document.comments);
    let texts = |own: &Manuscript| own.texts();
    assert_eq!(texts(&again), texts(&document));
}

#[test]
fn tables_sections_and_pictures_survive() {
    let edge = Edge {
        stroke: Stroke::Double,
        width: 6,
        color: Some([1, 2, 3]),
        space: 0,
    };
    let cell = |text: &str, columns: usize, merge: Merge| Cell {
        columns,
        merge,
        edges: [Some(edge); 4],
        fill: Some([0xEE, 0xF0, 0xF2]),
        blocks: if text.is_empty() {
            Vec::new()
        } else {
            vec![line(text)]
        },
        ..Cell::default()
    };
    let inner = Table {
        widths: vec![700],
        rows: vec![Row {
            cells: vec![cell("Внутри", 1, Merge::None)],
            ..Row::default()
        }],
        ..Table::default()
    };
    let mut nested = cell("Слева", 1, Merge::Start);
    nested.blocks.push(Block::Table(inner));
    nested.blocks.push(line("После"));
    let table = Table {
        widths: vec![2000, 3000],
        rows: vec![
            Row {
                cells: vec![nested, cell("Справа", 1, Merge::None)],
                height: Some((400, true)),
                is_heading: true,
            },
            Row {
                cells: vec![cell("", 1, Merge::Below), cell("Ниже", 1, Merge::None)],
                ..Row::default()
            },
        ],
        margins: Some([10, 108, 20, 108]),
        ..Table::default()
    };
    let floating = Place::Floating {
        left: 300,
        top: -200,
        wrap: Wrap::Behind,
    };
    let mut document = Manuscript::standard();
    document.blocks = vec![
        Block::Table(table.clone()),
        block(vec![Piece::Picture(picture(Place::Inline))]),
        block(vec![Piece::Picture(picture(floating)), plain("Рядом")]),
    ];
    let first = Section {
        end: 2,
        columns: 2,
        gap: 500,
        headers: Bands {
            every: Some(vec![line("Верх")]),
            ..Bands::default()
        },
        number_from: Some(5),
        ..Section::default()
    };
    let last = Section {
        end: 3,
        start: Start::Continuous,
        columns: 1,
        gap: 720,
        ..Section::default()
    };
    document.sections = vec![first, last];
    let again = read(&document);
    assert_eq!(again.sections, document.sections);
    let Block::Table(own) = &again.blocks[0] else {
        panic!("ожидалась таблица");
    };
    assert_eq!(own.widths, table.widths);
    assert_eq!(own.margins, table.margins);
    assert_eq!(own.rows[0].height, Some((400, true)));
    assert_eq!(own.rows[0].cells[1], table.rows[0].cells[1]);
    assert_eq!(own.rows[1].cells[0].merge, Merge::Below);
    for index in [1, 2] {
        assert_eq!(
            paragraph(&again.blocks[index]).pieces,
            paragraph(&document.blocks[index]).pieces
        );
    }
}
