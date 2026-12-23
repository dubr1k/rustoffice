//! Строки и столбцы таблиц: вставка, удаление, отмена и повторное чтение.

use ro_codecs::Limits;
use ro_docx::DocxFile;
use ro_opc::Package;
use ro_writer::{Axis, Document, LayoutEdit, ParagraphId, Position, Selection, WriterSession};

const W01: &[u8] = include_bytes!("../../../../fixtures/synthetic/W01.docx");
const TABLE: &str = r#"<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="2000"/><w:gridCol w:w="3000"/></w:tblGrid><w:tr w14:paraId="0000AAA1"><w:trPr><w:cantSplit/><w:tblHeader/></w:trPr><w:tc><w:tcPr><w:tcW w:w="2000" w:type="dxa"/><w:shd w:val="clear" w:fill="DDEEFF"/></w:tcPr><w:p w14:paraId="0000AAA2"><w:pPr><w:jc w:val="center"/><w:rPr><w:b/></w:rPr></w:pPr><w:r><w:t>Имя</w:t></w:r></w:p></w:tc><w:tc><w:tcPr><w:tcW w:w="3000" w:type="dxa"/></w:tcPr><w:p><w:r><w:t>Сумма</w:t></w:r></w:p></w:tc></w:tr><w:tr><w:tc><w:tcPr><w:tcW w:w="2000" w:type="dxa"/></w:tcPr><w:p><w:bookmarkStart w:id="5" w:name="метка"/><w:r><w:t>Анна</w:t></w:r><w:bookmarkEnd w:id="5"/></w:p><w:p><w:r><w:t>ещё</w:t></w:r></w:p></w:tc><w:tc><w:tcPr><w:tcW w:w="3000" w:type="dxa"/></w:tcPr><w:p><w:r><w:t>10</w:t></w:r></w:p></w:tc></w:tr><w:tr><w:tc><w:tcPr><w:tcW w:w="2000" w:type="dxa"/></w:tcPr><w:p><w:r><w:t>Борис</w:t></w:r></w:p></w:tc><w:tc><w:tcPr><w:tcW w:w="3000" w:type="dxa"/></w:tcPr><w:p><w:commentRangeStart w:id="0"/><w:r><w:t>20</w:t></w:r><w:commentRangeEnd w:id="0"/></w:p></w:tc></w:tr></w:tbl>"#;

fn xml(bytes: &[u8]) -> String {
    let package = Package::open(bytes.to_vec(), Limits::default()).unwrap();
    String::from_utf8(package.part("word/document.xml").unwrap().to_vec()).unwrap()
}

/// W01, в котором таблица заменена.
fn with_table(table: &str) -> Vec<u8> {
    let mut package = Package::open(W01.to_vec(), Limits::default()).unwrap();
    let source = xml(W01);
    let start = source.find("<w:tbl>").unwrap();
    let end = source.find("</w:tbl>").unwrap() + "</w:tbl>".len();
    let mut source = source[..start].to_owned() + table + &source[end..];
    if !source.contains("xmlns:w14") {
        let at = source.find("<w:document").unwrap() + "<w:document".len();
        source.insert_str(
            at,
            " xmlns:w14=\"http://schemas.microsoft.com/office/word/2010/wordml\"",
        );
    }
    package
        .replace("word/document.xml", source.into_bytes())
        .unwrap();
    package.to_bytes().unwrap()
}

fn open(table: &str) -> (DocxFile, WriterSession, Vec<u8>) {
    let bytes = with_table(table);
    let (file, document) = DocxFile::open(bytes.clone(), Limits::default()).unwrap();
    (file, WriterSession::new(document), bytes)
}

fn at(document: &Document, text: &str) -> Selection {
    let found = document.find(text).remove(0);
    Selection::within(found.paragraph, found.range)
}

fn layout(session: &mut WriterSession, text: &str, change: LayoutEdit) {
    let selection = at(session.model(), text);
    let edit = session.model().layout_edit(&selection, &change).unwrap();
    session.commit(edit).unwrap();
}

/// Тексты ячеек по строкам.
fn grid(document: &Document) -> Vec<Vec<String>> {
    let table = &document.tables[0];
    let cell = |row, column| {
        let inside = document.cell(0, row, column);
        let texts: Vec<_> = inside.map(|paragraph| paragraph.visible_text()).collect();
        texts.join("/")
    };
    (0..table.rows)
        .map(|row| (0..table.columns).map(|column| cell(row, column)).collect())
        .collect()
}

fn saved(file: &DocxFile, session: &WriterSession) -> (String, Document) {
    let bytes = file.write(session.model()).unwrap();
    let (_, document) = DocxFile::open(bytes.clone(), Limits::default()).unwrap();
    assert_eq!(grid(&document), grid(session.model()));
    (xml(&bytes), document)
}

/// Строки исходного XML, которые не должны меняться.
fn source_rows(table: &str) -> Vec<&str> {
    table
        .split_inclusive("</w:tr>")
        .filter_map(|part| Some(&part[part.find("<w:tr")?..]))
        .filter(|part| part.ends_with("</w:tr>"))
        .collect()
}

#[test]
fn new_row_keeps_neighbours_byte_for_byte() {
    let (file, mut session, bytes) = open(TABLE);
    layout(
        &mut session,
        "Имя",
        LayoutEdit::InsertLine(Axis::Rows, true),
    );
    let caret = session.selection().head;
    let typed = session
        .model()
        .insert_text(&Selection::caret(caret), "Вера\nвторой")
        .unwrap();
    session.commit(typed).unwrap();
    assert_eq!(grid(session.model())[1], ["Вера/второй", ""]);
    let (text, document) = saved(&file, &session);
    for row in source_rows(TABLE) {
        assert!(text.contains(row), "{row}");
    }
    // Свойства образца сохраняются, его номера и повтор заголовка — нет.
    assert_eq!(text.matches("<w:cantSplit/>").count(), 2);
    assert_eq!(text.matches("<w:tblHeader/>").count(), 1);
    assert_eq!(text.matches("w:fill=\"DDEEFF\"").count(), 2);
    assert_eq!(text.matches("0000AAA1").count(), 1);
    assert_eq!(text.matches("0000AAA2").count(), 1);
    assert_eq!(document.tables[0].rows, 4);
    while session.undo() {}
    assert_eq!(xml(&file.write(session.model()).unwrap()), xml(&bytes));
    while session.redo() {}
    assert_eq!(saved(&file, &session).0, text);
}

#[test]
fn row_above_header_stays_a_header() {
    let (file, mut session, _) = open(TABLE);
    layout(
        &mut session,
        "Имя",
        LayoutEdit::InsertLine(Axis::Rows, false),
    );
    assert_eq!(grid(session.model())[0], ["", ""]);
    let (text, _) = saved(&file, &session);
    assert_eq!(text.matches("<w:tblHeader/>").count(), 2);
}

#[test]
fn removed_row_leaves_bookmarks_and_returns_on_undo() {
    let (file, mut session, bytes) = open(TABLE);
    layout(&mut session, "Анна", LayoutEdit::RemoveLine(Axis::Rows));
    assert_eq!(grid(session.model()), [["Имя", "Сумма"], ["Борис", "20"]]);
    let (text, _) = saved(&file, &session);
    assert_eq!(text.matches("w:name=\"метка\"").count(), 1);
    assert_eq!(text.matches("<w:bookmarkEnd w:id=\"5\"/>").count(), 1);
    assert_eq!(
        text.matches("<w:tr>").count() + text.matches("<w:tr ").count(),
        2
    );
    assert!(text.contains(source_rows(TABLE)[2]));
    assert!(session.undo());
    assert_eq!(xml(&file.write(session.model()).unwrap()), xml(&bytes));
}

#[test]
fn columns_share_and_return_width() {
    let (file, mut session, bytes) = open(TABLE);
    layout(
        &mut session,
        "Сумма",
        LayoutEdit::InsertLine(Axis::Columns, true),
    );
    assert_eq!(session.model().tables[0].widths, [2000, 1500, 1500]);
    assert_eq!(grid(session.model())[1], ["Анна/ещё", "10", ""]);
    let (text, document) = saved(&file, &session);
    assert_eq!(document.tables[0].widths, [2000, 1500, 1500]);
    assert_eq!(text.matches("<w:gridCol ").count(), 3);
    assert_eq!(
        text.matches("<w:tcW w:w=\"1500\" w:type=\"dxa\"/>").count(),
        6
    );
    layout(&mut session, "Имя", LayoutEdit::RemoveLine(Axis::Columns));
    assert_eq!(session.model().tables[0].widths, [3500, 1500]);
    let (_, document) = saved(&file, &session);
    assert_eq!(document.tables[0].widths, [3500, 1500]);
    while session.undo() {}
    assert_eq!(xml(&file.write(session.model()).unwrap()), xml(&bytes));
}

#[test]
fn percent_widths_do_not_mix_with_points() {
    let table = TABLE
        .replace("w:w=\"2000\" w:type=\"dxa\"", "w:w=\"2000\" w:type=\"pct\"")
        .replace("w:w=\"3000\" w:type=\"dxa\"", "w:w=\"3000\" w:type=\"pct\"");
    let (file, mut session, _) = open(&table);
    layout(
        &mut session,
        "Сумма",
        LayoutEdit::InsertLine(Axis::Columns, true),
    );
    let (text, _) = saved(&file, &session);
    assert!(!text.contains("w:type=\"pct\""));
    assert_eq!(
        text.matches("<w:tcW w:w=\"2000\" w:type=\"dxa\"/>").count(),
        3
    );
}

#[test]
fn several_lines_and_limits() {
    let (file, mut session, _) = open(TABLE);
    let document = session.model();
    let selection = Selection {
        anchor: at(document, "Борис").head,
        head: at(document, "Анна").anchor,
    };
    let edit = LayoutEdit::InsertLine(Axis::Rows, false);
    let edit = document.layout_edit(&selection, &edit).unwrap();
    session.commit(edit).unwrap();
    assert_eq!(session.model().tables[0].rows, 5);
    assert_eq!(grid(session.model())[3][0], "Анна/ещё");
    saved(&file, &session);
    assert!(session.undo());
    let document = session.model();
    assert!(document.remove_table_lines(0, Axis::Rows, 0, 3).is_err());
    assert!(document.remove_table_lines(0, Axis::Rows, 2, 2).is_err());
    assert!(document.insert_table_lines(0, Axis::Rows, 4, 1).is_err());
    assert!(document.insert_table_lines(1, Axis::Rows, 0, 1).is_err());
    assert!(
        document
            .insert_table_lines(0, Axis::Columns, 0, 12)
            .is_err()
    );
    let body = Selection::caret(Position::new(ParagraphId(0), 0));
    let edit = LayoutEdit::InsertLine(Axis::Rows, true);
    assert!(document.layout_edit(&body, &edit).is_err());
}

#[test]
fn complex_tables_are_protected() {
    let cell = "<w:tcW w:w=\"2000\" w:type=\"dxa\"/>";
    let samples = [
        // Продолжение без начала и лишний столбец в строке.
        TABLE.replacen(cell, &format!("{cell}<w:vMerge/>"), 1),
        TABLE.replacen(cell, &format!("{cell}<w:gridSpan w:val=\"2\"/>"), 1),
        TABLE.replacen(
            "<w:cantSplit/>",
            "<w:cantSplit/><w:ins w:id=\"9\" w:author=\"А\"/>",
            1,
        ),
        TABLE.replacen("<w:gridCol w:w=\"2000\"/>", "", 1),
        TABLE.replacen(
            "w:name=\"метка\"",
            "w:name=\"метка\" w:colFirst=\"0\" w:colLast=\"0\"",
            1,
        ),
        TABLE.replacen("</w:p></w:tc>", &format!("</w:p>{TABLE}<w:p/></w:tc>"), 1),
    ];
    for sample in samples {
        let (file, session, bytes) = open(&sample);
        let document = session.model();
        assert!(
            document.insert_table_lines(0, Axis::Rows, 1, 1).is_err(),
            "{sample}"
        );
        assert!(document.remove_table_lines(0, Axis::Columns, 0, 1).is_err());
        assert_eq!(xml(&file.write(document).unwrap()), xml(&bytes));
    }
}

/// Случайная смесь правок: `write` сам сверяет записанное с моделью.
#[test]
fn random_structure_edits_survive_saving() {
    let mut state = 0x2026_1221_u64;
    let mut random = move |limit: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % limit.max(1) as u64) as usize
    };
    let mut applied = 0;
    for _ in 0..40 {
        let (file, mut session, bytes) = open(TABLE);
        for step in 0..14 {
            let document = session.model();
            let axis = [Axis::Rows, Axis::Columns][random(2)];
            let line = random(document.tables[0].count(axis) as usize + 1) as u32;
            let edit = match random(5) {
                0 | 1 => document.insert_table_lines(0, axis, line, 1 + random(2) as u32),
                2 => document.remove_table_lines(0, axis, line, 1),
                _ => {
                    let cells: Vec<_> = document
                        .paragraphs()
                        .iter()
                        .filter(|p| p.place != ro_writer::Place::Body)
                        .map(|p| p.id)
                        .collect();
                    let id = cells[random(cells.len())];
                    let text = [format!("т{step}"), format!("а{step}\nб")][random(2)].clone();
                    document.insert_text(&Selection::caret(Position::new(id, 0)), &text)
                }
            };
            let Ok(edit) = edit else { continue };
            session.commit(edit).unwrap();
            applied += 1;
            if random(5) == 0 {
                session.undo();
            }
            saved(&file, &session);
        }
        while session.undo() {}
        assert_eq!(xml(&file.write(session.model()).unwrap()), xml(&bytes));
    }
    assert!(applied > 200, "{applied}");
}
