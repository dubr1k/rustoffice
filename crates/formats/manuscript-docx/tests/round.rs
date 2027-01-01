//! Документ, записанный в DOCX, читается обратно тем же.

use ro_codecs::Limits;
use ro_manuscript::{
    Align, Block, Break, Cell, Comment, Edge, List, Manuscript, Merge, Note, NoteKind, Paragraph,
    Piece, Row, Script, Section, Table, TextLook,
};
use ro_opc::Package;
use ro_properties::Property;

fn plain(text: &str) -> Block {
    let mut paragraph = Paragraph::default();
    paragraph.push(text, &TextLook::default());
    Block::Paragraph(paragraph)
}

fn sample() -> Manuscript {
    let mut manuscript = Manuscript::standard();
    manuscript.properties.set(Property::Title, "Отчёт");
    manuscript.lists.push(List::simple(true));
    let mut first = Paragraph {
        style: Some("Heading1".into()),
        ..Paragraph::default()
    };
    first.look.align = Some(Align::Center);
    first.look.list = Some((0, 2));
    first.push("Глава\tи\nстрока", &TextLook::default());
    let inner = vec![Piece::Text("ссылка".into(), TextLook::default())];
    first.pieces.extend([
        Piece::BookmarkStart("место".into()),
        Piece::Link("https://example.org/?a=1&b=2".into(), inner.clone()),
        Piece::BookmarkEnd("место".into()),
        Piece::Field("PAGE".into(), inner),
        Piece::CommentStart(0),
        Piece::Note(
            0,
            TextLook {
                script: Some(Script::Above),
                ..TextLook::default()
            },
        ),
        Piece::CommentEnd(0),
        Piece::Break(Break::Page),
    ]);
    let cell = |text: &str, merge: Merge| Cell {
        columns: 1,
        merge,
        edges: [Some(Edge {
            width: 4,
            ..Edge::default()
        }); 4],
        fill: Some([1, 2, 3]),
        blocks: vec![plain(text)],
        ..Cell::default()
    };
    let row = |merge: Merge| Row {
        cells: vec![cell("а", merge), cell("б", Merge::None)],
        ..Row::default()
    };
    manuscript.blocks = vec![
        Block::Paragraph(first),
        Block::Table(Table {
            widths: vec![2000, 3000],
            rows: vec![row(Merge::Start), row(Merge::Below)],
            ..Table::default()
        }),
        plain("конец"),
    ];
    manuscript.notes = vec![Note {
        kind: NoteKind::Footnote,
        blocks: vec![plain("сноска")],
    }];
    manuscript.comments = vec![Comment {
        author: "А".into(),
        initials: "А".into(),
        date: "2026-12-22T10:00:00Z".into(),
        blocks: vec![plain("примечание")],
    }];
    let mut one = Section {
        end: 1,
        ..Section::default()
    };
    one.headers.every = Some(vec![plain("верх")]);
    manuscript.sections = vec![one, Section::default()];
    manuscript
}

#[test]
fn nothing_is_lost_on_the_way() {
    let manuscript = sample();
    let bytes = ro_manuscript_docx::write(&manuscript, &Limits::default()).unwrap();
    let package = Package::open(bytes, Limits::default()).unwrap();
    let (again, losses) = ro_manuscript_docx::read(&package).unwrap();
    assert!(losses.is_empty());
    assert_eq!(again.blocks.len(), manuscript.blocks.len());
    for (left, right) in again.blocks.iter().zip(&manuscript.blocks) {
        match (left, right) {
            (Block::Paragraph(left), Block::Paragraph(right)) => assert_eq!(left, right),
            (Block::Table(left), Block::Table(right)) => {
                assert_eq!(left.widths, right.widths);
                assert_eq!(left.rows, right.rows);
            }
            _ => panic!("блоки поменялись местами"),
        }
    }
    assert_eq!(again.notes, manuscript.notes);
    assert_eq!(again.comments, manuscript.comments);
    assert_eq!(again.styles, manuscript.styles);
    assert_eq!(again.lists, manuscript.lists);
    assert_eq!(again.sections[0].headers, manuscript.sections[0].headers);
    assert_eq!(again.sections[0].end, 1);
    assert_eq!(again.properties.get(Property::Title), "Отчёт");
}

#[test]
fn dangerous_fields_leave_only_text() {
    let mut manuscript = Manuscript::standard();
    let mut paragraph = Paragraph::default();
    let result = vec![Piece::Text("5".into(), TextLook::default())];
    let code = "DDEAUTO cmd".to_owned();
    paragraph.pieces.push(Piece::Field(code, result.clone()));
    manuscript.blocks.push(Block::Paragraph(paragraph));
    let bytes = ro_manuscript_docx::write(&manuscript, &Limits::default()).unwrap();
    let package = Package::open(bytes, Limits::default()).unwrap();
    let (again, _) = ro_manuscript_docx::read(&package).unwrap();
    let Block::Paragraph(paragraph) = &again.blocks[0] else {
        panic!("ожидался абзац");
    };
    assert_eq!(paragraph.pieces, result);
}

#[test]
fn cell_margins_override_row_and_table_by_side_after_an_edit() {
    let bytes = ro_manuscript_docx::write(&Manuscript::standard(), &Limits::default()).unwrap();
    let mut package = Package::open(bytes, Limits::default()).unwrap();
    let name = "word/document.xml";
    let table = r#"<w:body><w:tbl>
        <w:tblPr><w:tblCellMar><w:top w:w="40"/><w:left w:w="20"/></w:tblCellMar></w:tblPr>
        <w:tr><w:tblPrEx><w:tblCellMar><w:top w:w="60"/><w:start w:w="80"/></w:tblCellMar></w:tblPrEx>
        <w:tc><w:tcPr><w:tcMar><w:top w:type="nil"/><w:end w:w="35" w:type="dxa"/></w:tcMar></w:tcPr>
        <w:p><w:r><w:t>Черновик</w:t></w:r></w:p></w:tc>
        <w:tc><w:p><w:r><w:t>Итог</w:t></w:r></w:p></w:tc></w:tr>
        <w:tr><w:tc><w:p/></w:tc><w:tc><w:p/></w:tc></w:tr></w:tbl>"#;
    let xml = String::from_utf8(package.part(name).unwrap().to_vec()).unwrap();
    package
        .replace(name, xml.replacen("<w:body>", table, 1).into_bytes())
        .unwrap();
    let (mut document, _) = ro_manuscript_docx::read(&package).unwrap();
    let Block::Table(first) = &mut document.blocks[0] else {
        panic!()
    };
    first.rows[0].cells[0].blocks = vec![plain("Утверждено")];
    let bytes = ro_manuscript_docx::write(&document, &Limits::default()).unwrap();
    let package = Package::open(bytes, Limits::default()).unwrap();
    let (again, _) = ro_manuscript_docx::read(&package).unwrap();
    let Block::Table(table) = &again.blocks[0] else {
        panic!()
    };
    assert_eq!(table.cell_margins(&table.rows[0].cells[0]), [0, 35, 0, 80]);
    assert_eq!(
        table.cell_margins(&table.rows[0].cells[1]),
        [60, 108, 0, 80]
    );
    assert_eq!(
        table.cell_margins(&table.rows[1].cells[0]),
        [40, 108, 0, 20]
    );
    assert_eq!(again.texts(), document.texts());
}

/// Стиль таблицы в общем описании не хранится, его вид ложится на ячейки.
#[test]
fn a_table_style_reaches_the_cells() {
    let line = |name: &str, size: u8| format!("<w:{name} w:val=\"single\" w:sz=\"{size}\"/>");
    let part = |kind: &str, fill: &str, more: &str| {
        format!(
            "<w:tblStylePr w:type=\"{kind}\">{more}<w:tcPr>{}<w:shd w:val=\"clear\" w:fill=\"{fill}\"/></w:tcPr></w:tblStylePr>",
            if kind == "firstRow" {
                format!("<w:tcBorders>{}</w:tcBorders>", line("bottom", 12))
            } else {
                String::new()
            }
        )
    };
    let style = format!(
        "<w:style w:type=\"table\" w:styleId=\"Bands\"><w:name w:val=\"Bands\"/><w:pPr><w:spacing w:after=\"0\" w:line=\"240\"/></w:pPr>\
         <w:tblPr><w:tblBorders>{}</w:tblBorders></w:tblPr>{}{}{}</w:style></w:styles>",
        line("insideH", 4),
        part("firstRow", "111111", ""),
        part("firstCol", "222222", "<w:rPr><w:b/></w:rPr>"),
        part("band1Horz", "333333", ""),
    );
    let paragraph = |look: &str, text: &str| {
        format!("<w:p><w:pPr>{look}</w:pPr><w:r><w:t>{text}</w:t></w:r></w:p>")
    };
    let row = |look: &str| {
        let cell = format!("<w:tc>{}</w:tc>", paragraph(look, "а"));
        format!("<w:tr>{}</w:tr>", cell.repeat(2))
    };
    let auto = "<w:spacing w:before=\"100\" w:beforeAutospacing=\"1\" w:afterAutospacing=\"1\"/>";
    let table = format!(
        "<w:body><w:tbl><w:tblPr><w:tblStyle w:val=\"Bands\"/><w:tblLook w:val=\"04A0\"/></w:tblPr>{}{}{}</w:tbl>{}{}",
        row(""),
        row("<w:spacing w:after=\"60\"/>"),
        row(""),
        paragraph(auto, "б"),
        paragraph(auto, "в"),
    );
    let bytes = ro_manuscript_docx::write(&Manuscript::standard(), &Limits::default()).unwrap();
    let mut package = Package::open(bytes, Limits::default()).unwrap();
    for (name, from, to) in [
        ("word/styles.xml", "</w:styles>", &style),
        ("word/document.xml", "<w:body>", &table),
    ] {
        let text = String::from_utf8(package.part(name).unwrap().to_vec()).unwrap();
        assert!(text.contains(from));
        let text = text.replacen(from, to, 1);
        package.replace(name, text.into_bytes()).unwrap();
    }
    let (read, _) = ro_manuscript_docx::read(&package).unwrap();
    let Block::Table(table) = &read.blocks[0] else {
        panic!("ожидалась таблица");
    };
    let fills = |row: usize| {
        table.rows[row]
            .cells
            .iter()
            .map(|cell| cell.fill.unwrap_or_default()[0])
            .collect::<Vec<_>>()
    };
    // Первый столбец важнее шапки, полосы считаются без неё.
    assert_eq!(
        [fills(0), fills(1), fills(2)],
        [vec![0x22, 0x11], vec![0x22, 0x33], vec![0x22, 0]]
    );
    let width = |row: usize, side: usize| table.rows[row].cells[1].edges[side].map(|own| own.width);
    assert_eq!(
        (width(0, 2), width(1, 2), width(2, 2)),
        (Some(12), Some(4), None)
    );
    let look = |row: usize, column: usize| {
        let Block::Paragraph(own) = &table.rows[row].cells[column].blocks[0] else {
            panic!("ожидался абзац");
        };
        own.clone()
    };
    assert_eq!(
        (look(0, 1).look.after, look(1, 1).look.after),
        (Some(0), Some(60))
    );
    assert_eq!(
        (look(1, 0).mark.bold, look(1, 1).mark.bold),
        (Some(true), None)
    );
    // Соседние промежутки «авто» дают один, а не два.
    let spaces = |at: usize| match &read.blocks[at] {
        Block::Paragraph(own) => (own.look.before, own.look.after),
        Block::Table(_) => panic!("ожидался абзац"),
    };
    assert_eq!(spaces(1), (Some(280), Some(280)));
    assert_eq!(spaces(2), (Some(0), Some(280)));
}
