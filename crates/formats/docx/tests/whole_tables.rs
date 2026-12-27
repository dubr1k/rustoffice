//! Вставка и удаление таблиц целиком: порядок блоков, отмена, сохранность.

use ro_codecs::Limits;
use ro_docx::DocxFile;
use ro_i18n::Language;
use ro_opc::Package;
use ro_writer::{
    Axis, Document, LayoutEdit, ParagraphId, Place, Position, Selection, WriterSession,
};

const W01: &[u8] = include_bytes!("../../../../fixtures/synthetic/W01.docx");

fn xml(bytes: &[u8]) -> String {
    let package = Package::open(bytes.to_vec(), Limits::default()).unwrap();
    String::from_utf8(package.part("word/document.xml").unwrap().to_vec()).unwrap()
}

/// W01 с другим телом документа. Свойства раздела остаются.
fn with_body(body: &str) -> Vec<u8> {
    let mut package = Package::open(W01.to_vec(), Limits::default()).unwrap();
    let source = xml(W01);
    let start = source.find("<w:body>").unwrap() + "<w:body>".len();
    let end = source.rfind("<w:sectPr>").unwrap();
    let source = source[..start].to_owned() + body + &source[end..];
    package
        .replace("word/document.xml", source.into_bytes())
        .unwrap();
    package.to_bytes().unwrap()
}

fn open(bytes: &[u8]) -> (DocxFile, WriterSession) {
    let (file, document) = DocxFile::open(bytes.to_vec(), Limits::default()).unwrap();
    (file, WriterSession::new(document))
}

fn text(value: &str) -> String {
    format!("<w:p><w:r><w:t>{value}</w:t></w:r></w:p>")
}

fn table(value: &str) -> String {
    format!(
        "<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w=\"2000\"/></w:tblGrid><w:tr><w:tc><w:tcPr/>{}</w:tc></w:tr></w:tbl>",
        text(value)
    )
}

fn caret(document: &Document, index: usize) -> Selection {
    Selection::caret(Position::new(document.paragraphs()[index].id, 0))
}

/// Порядок блоков: текст абзаца или номер таблицы с её текстом.
fn blocks(document: &Document) -> Vec<String> {
    let one = |paragraph: &ro_writer::Paragraph| match paragraph.place {
        Place::Body => paragraph.visible_text(),
        Place::Cell { table, row, column } => {
            format!("{table}/{row}/{column}:{}", paragraph.visible_text())
        }
    };
    document.paragraphs().iter().map(one).collect()
}

fn saved(file: &DocxFile, session: &WriterSession) -> String {
    let bytes = file.write(session.model()).unwrap();
    let (_, document) = DocxFile::open(bytes.clone(), Limits::default()).unwrap();
    assert_eq!(blocks(&document), blocks(session.model()));
    xml(&bytes)
}

fn insert(session: &mut WriterSession, index: usize, values: &[Vec<String>]) {
    let document = session.model();
    let columns = values[0].len() as u32;
    let edit = document.insert_table(
        &caret(document, index),
        values.len() as u32,
        columns,
        values,
    );
    session.commit(edit.unwrap()).unwrap();
}

fn remove(session: &mut WriterSession, number: usize) {
    let edit = session.model().remove_table(number).unwrap();
    session.commit(edit).unwrap();
}

fn row(values: &[&str]) -> Vec<Vec<String>> {
    vec![values.iter().map(|value| (*value).to_owned()).collect()]
}

#[test]
fn blank_document_gets_a_table() {
    let (file, document) = DocxFile::blank(Language::Russian).unwrap();
    let mut session = WriterSession::new(document);
    insert(&mut session, 0, &row(&["а", "б\nв", "<&>"]));
    assert_eq!(
        blocks(session.model()),
        ["0/0/0:а", "0/0/1:б", "0/0/1:в", "0/0/2:<&>", ""]
    );
    let table = &session.model().tables[0];
    // A4 без полей: 11906 - 1701 - 850.
    assert_eq!(table.widths.iter().sum::<u32>(), 9355);
    let source = saved(&file, &session);
    assert!(source.contains("<w:tblW w:w=\"9355\" w:type=\"dxa\"/>"));
    // Если в DOCX нет стиля обычной таблицы, Word выбирает другие поля.
    assert!(source.contains(concat!(
        r#"<w:tblCellMar><w:top w:w="0" w:type="dxa"/>"#,
        r#"<w:left w:w="108" w:type="dxa"/><w:bottom w:w="0" w:type="dxa"/>"#,
        r#"<w:right w:w="108" w:type="dxa"/></w:tblCellMar>"#,
    )));
    assert!(source.contains("<w:insideV w:val=\"single\""));
    // Новая таблица сразу поддерживает правку строк, столбцов и ширины.
    let at = caret(session.model(), 0);
    for edit in [
        LayoutEdit::InsertLine(Axis::Rows, true),
        LayoutEdit::InsertLine(Axis::Columns, false),
    ] {
        let edit = session.model().layout_edit(&at, &edit).unwrap();
        session.commit(edit).unwrap();
    }
    let edit = LayoutEdit::ColumnWidth(1000);
    let edit = session.model().layout_edit(&at, &edit).unwrap();
    session.commit(edit).unwrap();
    assert_eq!(session.model().tables[0].count(Axis::Rows), 2);
    saved(&file, &session);
}

#[test]
fn neighbours_stay_and_undo_restores_bytes() {
    let body = [text("а"), table("1"), text("б"), table("2"), text("в")].concat();
    let bytes = with_body(&body);
    let (file, mut session) = open(&bytes);
    // После текста перед таблицей нужен разделяющий абзац.
    insert(&mut session, 0, &row(&["новая"]));
    assert_eq!(
        blocks(session.model()),
        ["а", "0/0/0:новая", "", "1/0/0:1", "б", "2/0/0:2", "в"]
    );
    let source = saved(&file, &session);
    for part in [table("1"), table("2"), text("а"), text("б"), text("в")] {
        assert!(source.contains(&part), "{part}");
    }
    remove(&mut session, 1);
    saved(&file, &session);
    insert(&mut session, 6 - 1, &row(&["конец"]));
    assert_eq!(
        blocks(session.model()),
        [
            "а",
            "0/0/0:новая",
            "",
            "б",
            "1/0/0:2",
            "в",
            "2/0/0:конец",
            ""
        ]
    );
    let source = saved(&file, &session);
    assert!(!source.contains(&table("1")) && source.contains(&table("2")));
    while session.undo() {}
    assert_eq!(xml(&file.write(session.model()).unwrap()), xml(&bytes));
    while session.redo() {}
    assert_eq!(saved(&file, &session), source);
}

#[test]
fn new_paragraph_after_table_stays_below_it() {
    let body = [text("а"), table("1"), text("")].concat();
    let (file, mut session) = open(&with_body(&body));
    // Пустой абзац сразу после таблицы остаётся разделителем.
    insert(&mut session, 2, &row(&["н"]));
    assert_eq!(blocks(session.model()), ["а", "0/0/0:1", "", "1/0/0:н", ""]);
    saved(&file, &session);
    let document = session.model();
    let edit = document
        .insert_text(&caret(document, 4), "x\ny\nz")
        .unwrap();
    session.commit(edit).unwrap();
    saved(&file, &session);
}

#[test]
fn style_and_unknown_properties_do_not_leak_into_cells() {
    let first = "<w:p><w:pPr><w:pStyle w:val=\"Heading1\"/><w:pBdr><w:top w:val=\"single\"/></w:pBdr></w:pPr><w:r><w:rPr><w:b/></w:rPr><w:t>Глава</w:t></w:r></w:p>";
    let (file, mut session) = open(&with_body(&(first.to_owned() + &text("т"))));
    insert(&mut session, 0, &row(&["я", ""]));
    let source = saved(&file, &session);
    let start = source.find("<w:tbl>").unwrap();
    let cells = &source[start..source.find("</w:tbl>").unwrap()];
    assert!(!cells.contains("Heading1") && !cells.contains("pBdr") && !cells.contains("<w:b/>"));
}

#[test]
fn protected_tables_stay() {
    let simple = table("1");
    let nested = simple.replace("</w:tc>", &format!("{}<w:p/></w:tc>", table("2")));
    let row = "<w:tr><w:tc><w:tcPr/>";
    let samples = [
        nested,
        simple.replace(
            "<w:tr>",
            "<w:tr><w:trPr><w:del w:id=\"7\" w:author=\"А\"/></w:trPr>",
        ),
        simple.replace("<w:tr>", "<w:bookmarkStart w:id=\"7\" w:name=\"м\"/><w:tr>"),
        simple.replace(
            "</w:tbl>",
            &format!("{row}{}</w:tc></w:tr></w:tbl>", text("скрыто"))
                .replace("<w:tcPr/>", "<w:tcPr><w:vMerge/></w:tcPr>"),
        ),
        format!("<w:sdt><w:sdtContent>{simple}</w:sdtContent></w:sdt>"),
    ];
    for sample in samples {
        let bytes = with_body(&(sample.clone() + &text("т")));
        let (file, session) = open(&bytes);
        assert!(session.model().remove_table(0).is_err(), "{sample}");
        assert_eq!(xml(&file.write(session.model()).unwrap()), xml(&bytes));
    }
    // Единственный блок документа.
    let (_, session) = open(&with_body(&simple));
    let document = session.model();
    assert!(document.remove_table(0).is_err());
    let (_, session) = open(W01);
    let start = Selection::caret(Position::new(ParagraphId(0), 0));
    for (rows, columns) in [(0, 1), (1, 0), (1, 64), (40_000, 1)] {
        let edit = session.model().insert_table(&start, rows, columns, &[]);
        assert!(edit.is_err());
    }
}

#[test]
fn merged_table_is_removed_with_its_bookmarks_kept() {
    let merged = table("1").replace("<w:tcPr/>", "<w:tcPr><w:gridSpan w:val=\"1\"/></w:tcPr>");
    let merged = merged.replace(
        "<w:p><w:r>",
        "<w:p><w:bookmarkStart w:id=\"7\" w:name=\"м\"/><w:bookmarkEnd w:id=\"7\"/><w:r>",
    );
    let bytes = with_body(&[text("а"), merged, text("б")].concat());
    let (file, mut session) = open(&bytes);
    remove(&mut session, 0);
    let source = saved(&file, &session);
    assert!(!source.contains("<w:tbl>") && source.contains("w:name=\"м\""));
}

/// Случайная смесь: `write` сам сверяет записанное с моделью.
#[test]
fn random_blocks_survive_saving() {
    let mut state = 0x2026_1222_u64;
    let mut random = move |limit: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % limit.max(1) as u64) as usize
    };
    let body = [
        text("а"),
        table("1"),
        text("б"),
        text(""),
        table("2"),
        text("в"),
    ]
    .concat();
    let bytes = with_body(&body);
    let mut applied = 0;
    for _ in 0..60 {
        let (file, mut session) = open(&bytes);
        for step in 0..14 {
            let document = session.model();
            let index = random(document.paragraphs().len());
            let at = caret(document, index);
            let edit = match random(7) {
                0 | 1 => {
                    document.insert_table(&at, 1 + random(2) as u32, 1 + random(3) as u32, &[])
                }
                2 => document.remove_table(random(document.tables.len() + 1)),
                3 => document.layout_edit(&at, &LayoutEdit::InsertLine(Axis::Rows, step % 2 == 0)),
                4 => document.layout_edit(&at, &LayoutEdit::RemoveLine(Axis::Columns)),
                5 => document.delete_backward(&at),
                _ => document.insert_text(&at, ["к", "л\nм"][random(2)]),
            };
            let Ok(edit) = edit else { continue };
            if session.commit(edit).is_err() {
                continue;
            }
            applied += 1;
            if random(5) == 0 {
                session.undo();
            }
            saved(&file, &session);
        }
        while session.undo() {}
        assert_eq!(xml(&file.write(session.model()).unwrap()), xml(&bytes));
    }
    assert!(applied > 400, "{applied}");
}

#[test]
fn table_borders_preserve_attributes_and_undo_restores_bytes() {
    use ro_writer::TableBorders;
    let (file, mut session) = open(W01);
    let doc = session.model();
    assert_eq!(doc.tables[0].borders, TableBorders::Visible);
    let first = doc.cell(0, 0, 0).next().unwrap();
    let at = Selection::caret(Position::new(first.id, 0));
    let edit = doc
        .layout_edit(&at, &LayoutEdit::TableBorders(false))
        .unwrap();
    session.commit(edit).unwrap();
    let hidden = file.write(session.model()).unwrap();
    let source = xml(W01);
    let start = source.find("<w:tblBorders>").unwrap();
    let end = source.find("</w:tblBorders>").unwrap();
    let expected = source[start..end].replace("w:val=\"single\"", "w:val=\"nil\"");
    assert_eq!(
        xml(&hidden),
        format!("{}{expected}{}", &source[..start], &source[end..])
    );
    assert!(session.undo());
    assert_eq!(file.write(session.model()).unwrap(), W01);
    assert!(session.redo());
    assert_eq!(file.write(session.model()).unwrap(), hidden);

    let (file, mut session) = open(&hidden);
    assert_eq!(session.model().tables[0].borders, TableBorders::Hidden);
    session
        .commit(session.model().set_table_borders(0, true).unwrap())
        .unwrap();
    assert_eq!(saved(&file, &session), source);
}

#[test]
fn inherited_and_new_table_borders() {
    for properties in [
        "",
        "<w:tblPr/>",
        "<w:tblPr><w:tblW w:w=\"2000\" w:type=\"dxa\"/><w:shd w:val=\"clear\"/></w:tblPr>",
    ] {
        let bytes = with_body(&table("abc").replace("<w:tblPr/>", properties));
        let (file, mut session) = open(&bytes);
        session
            .commit(session.model().set_table_borders(0, true).unwrap())
            .unwrap();
        let xml = saved(&file, &session);
        assert_eq!(xml.matches("w:val=\"single\"").count(), 6);
        if properties.contains("shd") {
            assert!(xml.contains("</w:tblBorders><w:shd"));
        }
        assert!(session.undo());
        assert!(
            session
                .model()
                .set_border(0, Some(ro_writer::BorderSide::Left), false)
                .is_err()
        );
        assert_eq!(file.write(session.model()).unwrap(), bytes);
    }
    let (file, document) = DocxFile::blank(Language::Russian).unwrap();
    let mut session = WriterSession::new(document);
    insert(&mut session, 0, &row(&["а", "б"]));
    session
        .commit(session.model().set_table_borders(0, false).unwrap())
        .unwrap();
    let merge = session.model().merge_cells(0, (0, 0), (0, 1)).unwrap();
    session.commit(merge).unwrap();
    assert_eq!(saved(&file, &session).matches("w:val=\"nil\"").count(), 6);
}

#[test]
fn custom_borders_are_protected() {
    for sample in [
        table("a").replace(
            "<w:tcPr/>",
            "<w:tcPr><w:tcBorders><w:top w:val=\"double\"/></w:tcBorders></w:tcPr>",
        ),
        table("a").replace(
            "<w:tblPr/>",
            "<w:tblPr><w:tblBorders><w:left w:val=\"single\"/></w:tblBorders></w:tblPr>",
        ),
        table("a").replace("<w:tr>", "<w:tr><w:tblPrEx><w:tblBorders/></w:tblPrEx>"),
    ] {
        let bytes = with_body(&sample);
        let (file, session) = open(&bytes);
        assert!(session.model().set_table_borders(0, false).is_err());
        assert_eq!(file.write(session.model()).unwrap(), bytes);
    }
}

#[test]
fn show_borders_on_a_table_with_no_line_width() {
    let lines: String = ["top", "left", "bottom", "right", "insideH", "insideV"]
        .iter()
        .map(|name| format!("<w:{name} w:val=\"nil\"/>"))
        .collect();
    let properties = format!("<w:tblPr><w:tblBorders>{lines}</w:tblBorders></w:tblPr>");
    let bytes = with_body(&table("abc").replace("<w:tblPr/>", &properties));
    let (file, mut session) = open(&bytes);
    session
        .commit(session.model().set_table_borders(0, true).unwrap())
        .unwrap();
    let source = saved(&file, &session);
    assert_eq!(source.matches("w:sz=\"4\"").count(), 6);
    let again = session.model().set_table_borders(0, true).unwrap();
    assert!(again.operations.is_empty());
}

#[test]
fn each_border_roundtrips_without_rewriting_other_sides() {
    use ro_writer::BorderSide;
    let original = xml(W01);
    for (side, name) in BorderSide::ALL
        .into_iter()
        .zip(["top", "left", "bottom", "right", "insideH", "insideV"])
    {
        let (file, mut session) = open(W01);
        let at = Selection::caret(Position::new(
            session.model().cell(0, 0, 0).next().unwrap().id,
            0,
        ));
        let change = session
            .model()
            .layout_edit(&at, &LayoutEdit::TableBorder(side, false))
            .unwrap();
        session.commit(change).unwrap();
        let hidden = file.write(session.model()).unwrap();
        let start = original.find(&format!("<w:{name} ")).unwrap();
        let expected = original[..start].to_owned()
            + &original[start..].replacen("w:val=\"single\"", "w:val=\"nil\"", 1);
        assert_eq!(xml(&hidden), expected);
        assert!(session.undo());
        assert_eq!(file.write(session.model()).unwrap(), W01);
        let (file, mut session) = open(&hidden);
        assert!(
            session
                .model()
                .set_border(0, Some(side), false)
                .unwrap()
                .operations
                .is_empty()
        );
        session
            .commit(session.model().set_border(0, Some(side), true).unwrap())
            .unwrap();
        assert_eq!(saved(&file, &session), original);
    }
}

#[test]
fn border_style_roundtrip_changes_only_requested_attributes() {
    use ro_writer::BorderSide::*;
    let (file, mut session) = open(W01);
    let at = Selection::caret(Position::new(
        session.model().cell(0, 0, 0).next().unwrap().id,
        0,
    ));
    for size in [0, 1, 97, 255] {
        assert!(
            session
                .model()
                .style_border(0, Top, None, Some(size))
                .is_err()
        );
    }
    let edit = session
        .model()
        .layout_edit(
            &at,
            &LayoutEdit::BorderStyle(Right, Some([12, 34, 56]), Some(15)),
        )
        .unwrap();
    session.commit(edit).unwrap();
    let bytes = file.write(session.model()).unwrap();
    let source = xml(W01);
    let start = source.find("<w:right w:val=\"single\"").unwrap();
    let expected = source[..start].to_owned()
        + &source[start..]
            .replacen("w:sz=\"4\"", "w:sz=\"15\"", 1)
            .replacen("808080", "0C2238", 1);
    assert_eq!(xml(&bytes), expected);
    assert!(session.undo());
    assert_eq!(file.write(session.model()).unwrap(), W01);
    assert!(session.redo());
    assert_eq!(file.write(session.model()).unwrap(), bytes);
    let (file, mut session) = open(&bytes);
    let style = session.model().tables[0].border_styles[Right as usize];
    assert_eq!(style.eighths, 15);
    assert_eq!(style.color, Some([12, 34, 56]));
    session
        .commit(session.model().set_border(0, Some(Right), false).unwrap())
        .unwrap();
    let hidden = file.write(session.model()).unwrap();
    session
        .commit(
            session
                .model()
                .style_border(0, Right, None, Some(96))
                .unwrap(),
        )
        .unwrap();
    assert_eq!(session.model().tables[0].borders.side(Right), Some(true));
    assert_eq!(
        saved(&file, &session),
        expected.replacen("w:sz=\"15\"", "w:sz=\"96\"", 1)
    );
    assert!(session.undo());
    assert_eq!(file.write(session.model()).unwrap(), hidden);
}

#[test]
fn border_style_keeps_theme_and_handles_new_tables() {
    use ro_writer::BorderSide::*;
    let mut package = Package::open(W01.to_vec(), Limits::default()).unwrap();
    let source = xml(W01).replacen(
        "<w:top w:val=\"single\"",
        "<w:top w:themeColor=\"accent1\" w:val=\"single\"",
        1,
    );
    package
        .replace("word/document.xml", source.into_bytes())
        .unwrap();
    let (file, mut session) = open(&package.to_bytes().unwrap());
    assert!(
        session
            .model()
            .style_border(0, Top, Some([1, 2, 3]), None)
            .is_err()
    );
    session
        .commit(
            session
                .model()
                .style_border(0, Horizontal, Some([1, 2, 3]), None)
                .unwrap(),
        )
        .unwrap();
    assert!(saved(&file, &session).contains("w:themeColor=\"accent1\""));

    let (file, document) = DocxFile::blank(Language::Russian).unwrap();
    let mut session = WriterSession::new(document);
    insert(&mut session, 0, &row(&["а", "б"]));
    session
        .commit(
            session
                .model()
                .style_border(0, Vertical, Some([11, 12, 13]), Some(2))
                .unwrap(),
        )
        .unwrap();
    assert!(
        saved(&file, &session)
            .contains("insideV w:val=\"single\" w:sz=\"2\" w:space=\"0\" w:color=\"0B0C0D\"")
    );
}

#[test]
fn nine_positions_roundtrip_one_or_all_and_undo() {
    use ro_writer::{Alignment, CellAlign};
    for v in [CellAlign::Top, CellAlign::Center, CellAlign::Bottom] {
        for h in [Alignment::Start, Alignment::Center, Alignment::End] {
            for whole in [false, true] {
                let (file, mut session) = open(W01);
                let doc = session.model();
                let first = doc.cell(0, 0, 0).next().unwrap();
                let at = Selection::caret(Position::new(first.id, 0));
                let edit = doc
                    .layout_edit(&at, &LayoutEdit::AlignCells(h, v, whole))
                    .unwrap();
                session.commit(edit).unwrap();
                let bytes = file.write(session.model()).unwrap();
                let (_, saved) = open(&bytes);
                let doc = saved.model();
                assert_eq!(doc.tables[0].cell_align(0, 0), v);
                assert_eq!(
                    doc.tables[0].cell_align(1, 1),
                    if whole { v } else { CellAlign::Top }
                );
                assert_eq!(doc.cell(0, 0, 0).next().unwrap().format.alignment, Some(h));
                if whole {
                    assert_eq!(doc.cell(0, 1, 1).next().unwrap().format.alignment, Some(h));
                }
                assert!(session.undo());
                assert_eq!(file.write(session.model()).unwrap(), W01);
                assert!(session.redo());
                assert_eq!(file.write(session.model()).unwrap(), bytes);
            }
        }
    }
}

#[test]
fn inserted_column_moves_alignment_and_preserves_every_paragraph() {
    use ro_writer::{Alignment, CellAlign};
    let (file, doc) = DocxFile::blank(Language::Russian).unwrap();
    let mut session = WriterSession::new(doc);
    insert(&mut session, 0, &row(&["а", "б\nв"]));
    let doc = session.model();
    let edit = doc
        .align_cells(&caret(doc, 1), Alignment::End, CellAlign::Bottom, false)
        .unwrap();
    session.commit(edit).unwrap();
    let edit = session
        .model()
        .insert_table_lines(0, Axis::Columns, 1, 1)
        .unwrap();
    session.commit(edit).unwrap();
    let bytes = file.write(session.model()).unwrap();
    let (_, saved) = open(&bytes);
    let doc = saved.model();
    assert_eq!(doc.tables[0].cell_align(0, 1), CellAlign::Top);
    assert_eq!(doc.tables[0].cell_align(0, 2), CellAlign::Bottom);
    assert_eq!(doc.cell(0, 0, 2).count(), 2);
    assert!(
        doc.cell(0, 0, 2)
            .all(|p| p.format.alignment == Some(Alignment::End))
    );
}

#[test]
fn centering_balances_only_inherited_single_paragraph_spacing() {
    use ro_writer::{Alignment, CellAlign};
    let (file, mut session) = open(W01);
    let doc = session.model();
    let first = doc.cell(0, 0, 0).next().unwrap();
    let original = doc.paragraph_format(first);
    let at = Selection::caret(Position::new(first.id, 0));
    session
        .commit(
            doc.align_cells(&at, Alignment::Center, CellAlign::Center, true)
                .unwrap(),
        )
        .unwrap();
    let (_, saved) = open(&file.write(session.model()).unwrap());
    let doc = saved.model();
    let f = doc.paragraph_format(doc.cell(0, 0, 0).next().unwrap());
    assert_eq!(f.space_before.unwrap_or(0), f.space_after.unwrap_or(0));
    assert_eq!(
        f.space_before.unwrap_or(0) + f.space_after.unwrap_or(0),
        original.space_before.unwrap_or(0) + original.space_after.unwrap_or(0)
    );
    let body = table("x").replace(
        "<w:p>",
        "<w:p><w:pPr><w:spacing w:before=\"20\" w:after=\"80\"/></w:pPr>",
    );
    let (file, mut session) = open(&with_body(&body));
    let doc = session.model();
    session
        .commit(
            doc.align_cells(&caret(doc, 0), Alignment::Center, CellAlign::Center, true)
                .unwrap(),
        )
        .unwrap();
    let (_, saved) = open(&file.write(session.model()).unwrap());
    let f = &saved.model().cell(0, 0, 0).next().unwrap().format;
    assert_eq!((f.space_before, f.space_after), (Some(20), Some(80)));
}
