//! Объединение и разделение ячеек: повторное чтение, отмена, отказы.

use ro_codecs::Limits;
use ro_docx::DocxFile;
use ro_opc::Package;
use ro_writer::{Axis, Document, LayoutEdit, Place, Position, Selection, WriterSession};

const W01: &[u8] = include_bytes!("../../../../fixtures/synthetic/W01.docx");

fn xml(bytes: &[u8]) -> String {
    let package = Package::open(bytes.to_vec(), Limits::default()).unwrap();
    String::from_utf8(package.part("word/document.xml").unwrap().to_vec()).unwrap()
}

/// Ячейка `имя` с одним абзацем и собственной заливкой.
fn cell(name: &str, width: u32, extra: &str) -> String {
    let text = match name {
        "" => "<w:p/>".to_owned(),
        name => format!("<w:p><w:r><w:t>{name}</w:t></w:r></w:p>"),
    };
    format!(
        "<w:tc><w:tcPr><w:tcW w:w=\"{width}\" w:type=\"dxa\"/>{extra}<w:shd w:val=\"clear\" w:fill=\"DDEEFF\"/></w:tcPr>{text}</w:tc>"
    )
}

fn row(cells: &[String]) -> String {
    format!("<w:tr>{}</w:tr>", cells.concat())
}

fn table(rows: &[String]) -> String {
    let columns = "<w:gridCol w:w=\"1000\"/><w:gridCol w:w=\"2000\"/><w:gridCol w:w=\"3000\"/>";
    format!(
        "<w:tbl><w:tblPr/><w:tblGrid>{columns}</w:tblGrid>{}</w:tbl>",
        rows.concat()
    )
}

/// Три строки и три столбца: `a1` … `c3`.
fn plain_rows() -> Vec<String> {
    let line = |number: u32| {
        row(&[
            cell(&format!("a{number}"), 1000, ""),
            cell(&format!("b{number}"), 2000, ""),
            cell(&format!("c{number}"), 3000, ""),
        ])
    };
    (1..=3).map(line).collect()
}

fn plain() -> String {
    table(&plain_rows())
}

const START: &str = "<w:vMerge w:val=\"restart\"/>";
const NEXT: &str = "<w:vMerge/>";

/// Блок 2 × 2 в углу, под ним широкая ячейка.
fn merged() -> String {
    let wide = "<w:gridSpan w:val=\"2\"/>";
    table(&[
        row(&[
            cell("блок", 3000, &format!("{wide}{START}")),
            cell("c1", 3000, ""),
        ]),
        row(&[
            cell("", 3000, &format!("{wide}{NEXT}")),
            cell("c2", 3000, ""),
        ]),
        row(&[
            cell("a3", 1000, ""),
            cell("широкая", 5000, "<w:gridSpan w:val=\"2\"/>"),
        ]),
    ])
}

fn file_with(table: &str) -> Vec<u8> {
    let mut package = Package::open(W01.to_vec(), Limits::default()).unwrap();
    let source = xml(W01);
    let start = source.find("<w:tbl>").unwrap();
    let end = source.find("</w:tbl>").unwrap() + "</w:tbl>".len();
    let source = source[..start].to_owned() + table + &source[end..];
    package
        .replace("word/document.xml", source.into_bytes())
        .unwrap();
    package.to_bytes().unwrap()
}

fn open(table: &str) -> (DocxFile, WriterSession, Vec<u8>) {
    let bytes = file_with(table);
    let (file, document) = DocxFile::open(bytes.clone(), Limits::default()).unwrap();
    (file, WriterSession::new(document), bytes)
}

type Seen = Vec<(u32, u32, u32, u32, String)>;

/// Ячейки таблицы: место, размер и текст.
fn cells(document: &Document) -> Seen {
    let layout = document.tables[0].layout();
    let rows = layout.iter().enumerate();
    let own = rows.flat_map(|(row, cells)| cells.iter().filter(move |c| c.row as usize == row));
    own.map(|area| {
        let inside = document.cell(0, area.row, area.column);
        let texts: Vec<_> = inside.map(|p| p.visible_text()).collect();
        assert!(!texts.is_empty(), "{area:?}");
        (
            area.row,
            area.column,
            area.rows,
            area.columns,
            texts.join("/"),
        )
    })
    .collect()
}

fn texts(document: &Document) -> Vec<String> {
    cells(document).into_iter().map(|cell| cell.4).collect()
}

fn saved(file: &DocxFile, session: &WriterSession) -> (String, Vec<u8>) {
    let bytes = file.write(session.model()).unwrap();
    let (_, document) = DocxFile::open(bytes.clone(), Limits::default()).unwrap();
    assert_eq!(cells(&document), cells(session.model()));
    assert_eq!(document.tables[0].widths, session.model().tables[0].widths);
    (xml(&bytes), bytes)
}

fn merge(session: &mut WriterSession, from: (u32, u32), to: (u32, u32)) {
    let edit = session.model().merge_cells(0, from, to).unwrap();
    session.commit(edit).unwrap();
}

fn split(session: &mut WriterSession, cell: (u32, u32)) {
    let edit = session.model().split_cell(0, cell).unwrap();
    session.commit(edit).unwrap();
}

fn undo_restores(file: &DocxFile, session: &mut WriterSession, bytes: &[u8]) {
    let after = session.model().clone();
    let mut steps = 0;
    while session.undo() {
        steps += 1;
    }
    assert_eq!(xml(&file.write(session.model()).unwrap()), xml(bytes));
    for _ in 0..steps {
        assert!(session.redo());
    }
    assert_eq!(cells(session.model()), cells(&after));
    saved(file, session);
}

#[test]
fn block_keeps_every_paragraph_and_neighbour() {
    let (file, mut session, bytes) = open(&plain());
    merge(&mut session, (1, 1), (0, 0));
    let own = cells(session.model());
    assert_eq!(own[0], (0, 0, 2, 2, "a1/b1/a2/b2".into()));
    assert_eq!(texts(session.model())[1..], ["c1", "c2", "a3", "b3", "c3"]);
    let (text, _) = saved(&file, &session);
    // Нетронутые ячейки и строка остаются байт в байт.
    assert!(text.contains(&plain_rows()[2]));
    for name in ["c1", "c2"] {
        assert!(text.contains(&cell(name, 3000, "")), "{name}");
    }
    let first = "<w:tcW w:w=\"3000\" w:type=\"dxa\"/><w:gridSpan w:val=\"2\"/><w:vMerge w:val=\"restart\"/><w:shd";
    assert_eq!(text.matches(first).count(), 1);
    assert_eq!(text.matches("<w:vMerge w:val=\"continue\"/>").count(), 1);
    assert_eq!(text.matches("<w:tc>").count(), 7);
    undo_restores(&file, &mut session, &bytes);
}

#[test]
fn empty_cells_leave_nothing_extra() {
    let blank = row(&[cell("", 1000, ""), cell("", 2000, ""), cell("c1", 3000, "")]);
    let (file, mut session, bytes) = open(&table(&[blank.clone(), blank]));
    merge(&mut session, (0, 0), (0, 1));
    assert_eq!(cells(session.model())[0], (0, 0, 1, 2, String::new()));
    merge(&mut session, (0, 0), (0, 2));
    assert_eq!(cells(session.model())[0], (0, 0, 1, 3, "c1".into()));
    let caret = session.selection().head.paragraph;
    assert_eq!(session.model().paragraph(caret).unwrap().text(), "c1");
    undo_restores(&file, &mut session, &bytes);
}

#[test]
fn split_returns_cells_that_can_be_filled() {
    let (file, mut session, bytes) = open(&merged());
    split(&mut session, (1, 1));
    assert_eq!(
        texts(session.model()),
        ["блок", "", "c1", "", "", "c2", "a3", "широкая"]
    );
    let target = session.model().cell(0, 1, 1).next().unwrap().id;
    let caret = Selection::caret(Position::new(target, 0));
    let typed = session
        .model()
        .insert_text(&caret, "новое\nвторое")
        .unwrap();
    session.commit(typed).unwrap();
    let (text, _) = saved(&file, &session);
    assert!(!text.contains("vMerge"));
    assert_eq!(text.matches("w:fill=\"DDEEFF\"").count(), 8);
    // Ширина делится по сетке таблицы.
    assert_eq!(text.matches("<w:tcW w:w=\"1000\"").count(), 3);
    assert_eq!(text.matches("<w:tcW w:w=\"2000\"").count(), 2);
    undo_restores(&file, &mut session, &bytes);
}

#[test]
fn merge_after_reopening_and_back() {
    let (file, mut session, _) = open(&plain());
    merge(&mut session, (0, 1), (2, 1));
    let (_, bytes) = saved(&file, &session);
    let (file, document) = DocxFile::open(bytes.clone(), Limits::default()).unwrap();
    let mut session = WriterSession::new(document);
    // Прежнее объединение входит в новое целиком.
    merge(&mut session, (0, 0), (2, 2));
    assert_eq!(
        texts(session.model()),
        ["a1/b1/b2/b3/c1/a2/c2/a3/c3"],
        "порядок чтения"
    );
    saved(&file, &session);
    split(&mut session, (2, 2));
    assert_eq!(cells(session.model()).len(), 9);
    saved(&file, &session);
    undo_restores(&file, &mut session, &bytes);
}

#[test]
fn new_table_is_written_with_merges() {
    let (file, mut session, bytes) = open(&plain());
    let start = Selection::caret(Position::new(session.model().paragraphs()[0].id, 0));
    let values = [vec!["x".to_owned(), "y".into()], vec!["z".into()]];
    let edit = session.model().insert_table(&start, 3, 3, &values).unwrap();
    session.commit(edit).unwrap();
    merge(&mut session, (0, 0), (1, 1));
    merge(&mut session, (2, 0), (2, 2));
    assert_eq!(cells(session.model())[0], (0, 0, 2, 2, "x/y/z".into()));
    for (axis, line) in [(Axis::Rows, 1), (Axis::Columns, 2)] {
        let edit = session.model().insert_table_lines(0, axis, line, 1);
        session.commit(edit.unwrap()).unwrap();
        saved(&file, &session);
    }
    let (text, _) = saved(&file, &session);
    assert!(text.contains(&plain()));
    undo_restores(&file, &mut session, &bytes);
}

/// Сноска, закладка, примечание и свойства абзаца переезжают вместе с текстом.
#[test]
fn linked_parts_move_with_their_paragraph() {
    let special = "<w:p w:rsidR=\"00AB12CD\"><w:pPr><w:jc w:val=\"right\"/></w:pPr><w:bookmarkStart w:id=\"77\" w:name=\"метка\"/><w:commentRangeStart w:id=\"0\"/><w:r><w:rPr><w:b/></w:rPr><w:t>b1</w:t></w:r><w:commentRangeEnd w:id=\"0\"/><w:bookmarkEnd w:id=\"77\"/><w:r><w:fldChar w:fldCharType=\"begin\"/></w:r><w:r><w:instrText>DATE</w:instrText></w:r><w:r><w:fldChar w:fldCharType=\"separate\"/></w:r><w:r><w:t>дата</w:t></w:r><w:r><w:fldChar w:fldCharType=\"end\"/></w:r></w:p>";
    let source = plain().replace("<w:p><w:r><w:t>b1</w:t></w:r></w:p>", special);
    let (file, mut session, bytes) = open(&source);
    merge(&mut session, (0, 0), (0, 1));
    let (text, _) = saved(&file, &session);
    assert_eq!(text.matches(special).count(), 1);
    // Перенесённый абзац по-прежнему правится точечно.
    let found = session.model().find("b1").remove(0);
    let place = Selection::within(found.paragraph, found.range);
    let typed = session.model().insert_text(&place, "иначе").unwrap();
    session.commit(typed).unwrap();
    let (text, _) = saved(&file, &session);
    assert!(text.contains(&special.replace(">b1<", ">иначе<")));
    undo_restores(&file, &mut session, &bytes);
}

#[test]
fn percent_and_automatic_widths_keep_their_units() {
    let source = plain()
        .replace("w:w=\"1000\" w:type=\"dxa\"", "w:w=\"800\" w:type=\"pct\"")
        .replace("w:w=\"3000\" w:type=\"dxa\"", "w:w=\"0\" w:type=\"auto\"");
    let (file, mut session, _) = open(&source);
    merge(&mut session, (0, 0), (0, 1));
    merge(&mut session, (1, 0), (2, 0));
    let (text, _) = saved(&file, &session);
    assert!(text.contains("w:w=\"2400\" w:type=\"pct\"/><w:gridSpan"));
    assert!(text.contains("w:w=\"800\" w:type=\"pct\"/><w:vMerge"));
    assert_eq!(text.matches("w:w=\"0\" w:type=\"auto\"").count(), 3);
}

#[test]
fn rows_grow_and_shrink_a_merged_cell() {
    let (file, mut session, bytes) = open(&merged());
    let change = |session: &mut WriterSession, is_new: bool, axis, at, count| {
        let document = session.model();
        let edit = match is_new {
            true => document.insert_table_lines(0, axis, at, count),
            false => document.remove_table_lines(0, axis, at, count),
        };
        session.commit(edit.unwrap()).unwrap();
        saved(&file, session);
    };
    // Внутри блока он растёт, под ним появляются отдельные ячейки.
    change(&mut session, true, Axis::Rows, 1, 2);
    assert_eq!(cells(session.model())[0], (0, 0, 4, 2, "блок".into()));
    change(&mut session, true, Axis::Rows, 5, 1);
    assert_eq!(cells(session.model()).last().unwrap().3, 2);
    // Начало блока удалено, но содержимое остаётся.
    change(&mut session, false, Axis::Rows, 0, 3);
    assert_eq!(cells(session.model())[0], (0, 0, 1, 2, "блок".into()));
    change(&mut session, true, Axis::Columns, 1, 1);
    assert_eq!(cells(session.model())[0].3, 3);
    change(&mut session, false, Axis::Columns, 0, 1);
    assert_eq!(cells(session.model())[0], (0, 0, 1, 2, "блок".into()));
    assert_eq!(session.model().tables[0].widths.iter().sum::<u32>(), 6000);
    undo_restores(&file, &mut session, &bytes);
}

#[test]
fn selection_drives_the_commands() {
    let (file, mut session, bytes) = open(&merged());
    let document = session.model();
    let at = |text: &str| Position::new(document.find(text).remove(0).paragraph, 0);
    let both = |anchor, head| Selection { anchor, head };
    let (block, c1, c2, a3) = (at("блок"), at("c1"), at("c2"), at("a3"));
    assert!(!document.can_merge_cells(&Selection::caret(block)));
    assert!(document.can_split_cell(&Selection::caret(block)));
    assert!(!document.can_split_cell(&Selection::caret(c1)));
    assert!(document.can_merge_cells(&both(c2, c1)));
    assert!(document.can_merge_cells(&both(c2, block)));
    // Прямоугольник от c2 до широкой ячейки разрезал бы блок.
    assert!(!document.can_merge_cells(&both(c2, at("широкая"))));
    let whole = document.selected_lines(&Selection::caret(block), Axis::Rows);
    assert_eq!(whole, Some((0, 0, 2)));
    let edit = document.layout_edit(&both(c1, c2), &LayoutEdit::MergeCells);
    session.commit(edit.unwrap()).unwrap();
    assert_eq!(cells(session.model())[1], (0, 2, 2, 1, "c1/c2".into()));
    // Вторая строка состоит из одних продолжений, но остаётся в таблице.
    saved(&file, &session);
    let caret = *session.selection();
    let edit = session.model().layout_edit(&caret, &LayoutEdit::SplitCell);
    session.commit(edit.unwrap()).unwrap();
    assert_eq!(cells(session.model())[2], (1, 2, 1, 1, String::new()));
    // Ширина столбца меняется и рядом с объединениями.
    let edit = session
        .model()
        .layout_edit(&Selection::caret(a3), &LayoutEdit::ColumnWidth(1500));
    session.commit(edit.unwrap()).unwrap();
    let (text, _) = saved(&file, &session);
    assert!(text.contains("<w:tcW w:w=\"4500\" w:type=\"dxa\"/><w:gridSpan"));
    undo_restores(&file, &mut session, &bytes);
}

#[test]
fn refusals_leave_the_file_alone() {
    let (_, session, _) = open(&merged());
    let document = session.model();
    for (from, to) in [
        ((0, 0), (1, 1)),
        ((2, 0), (2, 0)),
        ((0, 0), (3, 0)),
        ((0, 0), (0, 3)),
        // Граница проходит через широкую ячейку.
        ((0, 0), (2, 0)),
        ((1, 2), (2, 2)),
    ] {
        assert!(
            document.merge_cells(0, from, to).is_err(),
            "{from:?} {to:?}"
        );
    }
    assert!(document.merge_cells(1, (0, 0), (0, 1)).is_err());
    assert!(document.split_cell(0, (2, 0)).is_err());
    assert!(document.split_cell(0, (9, 9)).is_err());
    let hidden = "<w:p><w:r><w:t>скрыто</w:t></w:r></w:p>";
    let samples = [
        // Текст в продолжении Word не показывает.
        merged().replacen("<w:p/>", hidden, 1),
        merged().replacen(
            "<w:p/>",
            "<w:p><w:bookmarkStart w:id=\"77\" w:name=\"м\"/><w:bookmarkEnd w:id=\"77\"/></w:p>",
            1,
        ),
        // Ширина продолжения не совпала с началом.
        merged().replacen(NEXT, "", 1).replacen(START, NEXT, 1),
        plain().replacen(
            "<w:tr>",
            "<w:tr><w:trPr><w:gridAfter w:val=\"1\"/></w:trPr>",
            1,
        ),
        plain().replacen(
            "</w:p></w:tc>",
            &format!("</w:p>{}<w:p/></w:tc>", plain()),
            1,
        ),
        plain()
            .replacen("<w:tc>", "<w:sdt><w:sdtContent><w:tc>", 1)
            .replacen("</w:tc>", "</w:tc></w:sdtContent></w:sdt>", 1),
        plain().replacen(
            "<w:shd",
            "<w:cellMerge w:id=\"9\" w:author=\"А\" w:vMerge=\"rest\"/><w:shd",
            1,
        ),
        plain()
            .replacen(
                "<w:tr>",
                "<w:bookmarkStart w:id=\"77\" w:name=\"м\"/><w:tr>",
                1,
            )
            .replacen(
                "<w:r><w:t>b3",
                "<w:bookmarkEnd w:id=\"77\"/><w:r><w:t>b3",
                1,
            ),
    ];
    for sample in samples {
        let (file, session, bytes) = open(&sample);
        let document = session.model();
        assert!(document.merge_cells(0, (0, 0), (0, 2)).is_err(), "{sample}");
        assert!(document.split_cell(0, (0, 0)).is_err(), "{sample}");
        assert_eq!(xml(&file.write(document).unwrap()), xml(&bytes));
    }
}

#[test]
fn ranges_across_cells_keep_their_order() {
    let source = plain()
        .replace(
            "<w:p><w:r><w:t>c1",
            "<w:p><w:bookmarkStart w:id=\"77\" w:name=\"м\"/><w:r><w:t>c1",
        )
        .replace(
            "a2</w:t></w:r></w:p>",
            "a2</w:t></w:r><w:bookmarkEnd w:id=\"77\"/></w:p>",
        );
    let (file, mut session, _) = open(&source);
    // a2 оказалась бы раньше c1.
    let edit = session.model().merge_cells(0, (0, 0), (1, 0));
    assert!(edit.is_err());
    merge(&mut session, (0, 0), (1, 2));
    let (text, _) = saved(&file, &session);
    let start = text.find("<w:bookmarkStart w:id=\"77\"").unwrap();
    assert!(start < text.find("<w:bookmarkEnd w:id=\"77\"").unwrap());
}

/// Случайная смесь правок и повторных открытий. Объединение и разделение не
/// меняют непустых абзацев, `write` сам сверяет записанное с моделью.
#[test]
fn random_merges_survive_saving() {
    let mut state = 0x2026_1223_u64;
    let mut random = move |limit: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % limit.max(1) as u64) as usize
    };
    let content = |document: &Document| {
        let mut texts: Vec<String> = document
            .paragraphs()
            .iter()
            .map(|p| p.visible_text())
            .filter(|text| !text.is_empty())
            .collect();
        texts.sort();
        texts
    };
    let mut applied = [0; 5];
    for round in 0..80 {
        let source = [plain(), merged()][round % 2].clone();
        let (mut file, mut session, mut bytes) = open(&source);
        for step in 0..16 {
            let document = session.model();
            let axis = [Axis::Rows, Axis::Columns][random(2)];
            let known = &document.tables[0];
            let line = random(known.count(axis) as usize + 1) as u32;
            let mut spot = || {
                (
                    random(known.rows as usize) as u32,
                    random(known.columns as usize) as u32,
                )
            };
            let (from, to) = (spot(), spot());
            let kind = random(8);
            let (kind, edit) = match kind {
                0..=2 => (0, document.merge_cells(0, from, to)),
                3 => (1, document.split_cell(0, from)),
                4 => (
                    2,
                    document.insert_table_lines(0, axis, line, 1 + random(2) as u32),
                ),
                5 => (3, document.remove_table_lines(0, axis, line, 1)),
                _ => {
                    let inside = document.paragraphs().iter();
                    let inside: Vec<_> = inside.filter(|p| p.place != Place::Body).collect();
                    let id = inside[random(inside.len())].id;
                    let caret = Selection::caret(Position::new(id, 0));
                    let text = [format!("т{step}"), format!("а{step}\nб")][random(2)].clone();
                    (4, document.insert_text(&caret, &text))
                }
            };
            let Ok(edit) = edit else { continue };
            let before = content(document);
            session.commit(edit).unwrap();
            applied[kind] += 1;
            if kind < 3 {
                assert_eq!(content(session.model()), before);
            }
            if random(5) == 0 {
                session.undo();
            }
            let (_, written) = saved(&file, &session);
            if random(8) == 0 {
                undo_restores(&file, &mut session, &bytes);
                let (known, document) = DocxFile::open(written.clone(), Limits::default()).unwrap();
                (file, session, bytes) = (known, WriterSession::new(document), written);
            }
        }
        while session.undo() {}
        assert_eq!(xml(&file.write(session.model()).unwrap()), xml(&bytes));
    }
    assert!(applied.iter().all(|count| *count > 40), "{applied:?}");
}

#[test]
fn broken_vertical_merge_does_not_hide_the_text_below_a_gap_or_different_width() {
    let first = row(&[
        cell("a1", 1000, ""),
        cell("b1", 2000, START),
        cell("c1", 3000, ""),
    ]);
    let wide = r#"<w:gridSpan w:val="2"/>"#;
    let gap = row(&[cell("a2", 3000, wide), cell("c2", 3000, "")]);
    let next = row(&[
        cell("a3", 1000, ""),
        cell("b3", 2000, NEXT),
        cell("c3", 3000, ""),
    ]);
    let mismatch = row(&[
        cell("a2", 1000, ""),
        cell("b3", 5000, &format!("{wide}{NEXT}")),
    ]);
    for source in [
        table(&[first.clone(), gap, next]),
        table(&[first, mismatch]),
    ] {
        let (file, mut session, bytes) = open(&source);
        let doc = session.model();
        assert!(doc.tables[0].protected_structure);
        assert!(doc.paragraphs().iter().any(|p| p.visible_text() == "b3"));
        assert!(!doc.tables[0].spans.contains_key(&(0, 1)));
        let caret = Selection::caret(Position::new(doc.paragraphs()[0].id, 0));
        session
            .commit(doc.insert_text(&caret, "Новый ").unwrap())
            .unwrap();
        let data = file.write(session.model()).unwrap();
        assert!(xml(&data).contains(&source));
        let (_, read) = DocxFile::open(data, Limits::default()).unwrap();
        assert!(read.paragraphs().iter().any(|p| p.visible_text() == "b3"));
        assert!(session.undo());
        assert_eq!(file.write(session.model()).unwrap(), bytes);
    }
}
