//! Таблица в ячейке, линии из стиля и повтор строк заголовка.

use ro_codecs::Limits;
use ro_docx::DocxFile;
use ro_opc::Package;
use ro_writer::{Document, Place, Position, Selection, Table, WriterSession};

const W01: &[u8] = include_bytes!("../../../../fixtures/synthetic/W01.docx");
const TABLE: &str = "<w:tbl><w:tblPr><w:tblStyle w:val=\"Ruled\"/><w:tblLook w:firstRow=\"1\" w:noHBand=\"1\" w:noVBand=\"1\"/></w:tblPr><w:tblGrid><w:gridCol w:w=\"3000\"/><w:gridCol w:w=\"3000\"/></w:tblGrid>";

fn xml(bytes: &[u8]) -> String {
    let package = Package::open(bytes.to_vec(), Limits::default()).unwrap();
    String::from_utf8(package.part("word/document.xml").unwrap().to_vec()).unwrap()
}

fn sample(body: &str) -> Vec<u8> {
    let mut package = Package::open(W01.to_vec(), Limits::default()).unwrap();
    let source = xml(W01);
    let start = source.find("<w:body>").unwrap() + "<w:body>".len();
    let end = source.rfind("<w:sectPr>").unwrap();
    let source = source[..start].to_owned() + body + &source[end..];
    let styles = r#"<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
        <w:docDefaults><w:pPrDefault><w:pPr><w:spacing w:after="160" w:line="278" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults>
        <w:style w:type="paragraph" w:styleId="Loose"><w:pPr><w:spacing w:after="300"/></w:pPr></w:style>
        <w:style w:type="table" w:styleId="Base"><w:pPr><w:spacing w:after="0" w:line="240" w:lineRule="auto"/></w:pPr><w:tblPr><w:tblBorders>
            <w:top w:val="single" w:sz="4"/><w:insideH w:val="single" w:sz="4"/></w:tblBorders></w:tblPr></w:style>
        <w:style w:type="table" w:styleId="Ruled"><w:basedOn w:val="Base"/>
            <w:tblStylePr w:type="firstRow"><w:pPr><w:jc w:val="center"/></w:pPr><w:tcPr><w:tcBorders><w:bottom w:val="single" w:sz="16" w:color="112233"/></w:tcBorders></w:tcPr></w:tblStylePr></w:style>
        </w:styles>"#;
    let parts = [
        ("word/document.xml", source.as_str()),
        ("word/styles.xml", styles),
    ];
    for (name, text) in parts {
        package.replace(name, text.as_bytes().to_vec()).unwrap();
    }
    package.to_bytes().unwrap()
}

fn cell(properties: &str, value: &str) -> String {
    format!("<w:tc><w:tcPr>{properties}</w:tcPr><w:p><w:r><w:t>{value}</w:t></w:r></w:p></w:tc>")
}

fn body(first: &str) -> String {
    let row = |number: u32, own: &str| {
        let cells = cell(own, &format!("{number}а")) + &cell("", &format!("{number}б"));
        format!("<w:tr>{cells}</w:tr>")
    };
    format!(
        "{TABLE}{}{}</w:tbl><w:p/>",
        row(1, first),
        row(2, "") + &row(3, "")
    )
}

fn open(bytes: &[u8]) -> (DocxFile, WriterSession) {
    let (file, document) = DocxFile::open(bytes.to_vec(), Limits::default()).unwrap();
    (file, WriterSession::new(document))
}

fn saved(file: &DocxFile, session: &WriterSession) -> (String, Document) {
    let bytes = file.write(session.model()).unwrap();
    let (_, document) = DocxFile::open(bytes.clone(), Limits::default()).unwrap();
    (xml(&bytes), document)
}

fn widths(table: &Table, row: u32) -> [u8; 4] {
    let edges = table.cell_edges(&table.area_at(row, 0));
    edges.map(|edge| edge.map_or(0, |edge| edge.eighths))
}

#[test]
fn lines_come_from_the_style_and_the_cell() {
    let (_, session) = open(&sample(&body("")));
    let table = &session.model().tables[0];
    assert_eq!(widths(table, 0), [4, 0, 16, 0]);
    assert_eq!(widths(table, 1), [4, 0, 4, 0]);
    assert_eq!(widths(table, 2), [4, 0, 0, 0]);
    let own =
        "<w:tcBorders><w:left w:val=\"single\" w:sz=\"8\"/><w:bottom w:val=\"nil\"/></w:tcBorders>";
    let (_, session) = open(&sample(&body(own)));
    let table = &session.model().tables[0];
    assert!(table.border_overrides);
    assert_eq!(widths(table, 0), [4, 8, 0, 0]);
}

#[test]
fn heading_rows_are_written_and_undone() {
    let bytes = sample(&body(""));
    let (file, mut session) = open(&bytes);
    let edit = session.model().set_heading_rows(0, 2).unwrap();
    session.commit(edit).unwrap();
    let (source, copy) = saved(&file, &session);
    assert_eq!(copy.tables[0].heading_rows(), 2);
    assert_eq!(
        source.replace("<w:trPr><w:tblHeader/></w:trPr>", ""),
        xml(&bytes)
    );
    // Новая строка внутри заголовка тоже повторяется, под ним — нет.
    for (at, count) in [(1, 3), (3, 3)] {
        let edit = session
            .model()
            .insert_table_lines(0, ro_writer::Axis::Rows, at, 1);
        session.commit(edit.unwrap()).unwrap();
        assert_eq!(session.model().tables[0].heading_rows(), count);
        assert_eq!(saved(&file, &session).1.tables[0].heading_rows(), count);
    }
    while session.undo() {}
    assert_eq!(saved(&file, &session).0, xml(&bytes));
}

#[test]
fn nested_table_uses_the_remaining_width_after_inherited_and_local_margins() {
    let markup = r#"<w:tcMar><w:start w:w="400" w:type="dxa"/><w:top w:type="nil"/></w:tcMar>"#;
    let table = body(markup)
        .replace(
            "</w:tblPr>",
            r#"<w:tblCellMar><w:bottom w:w="80"/></w:tblCellMar></w:tblPr>"#,
        )
        .replacen(
            "<w:tr>",
            r#"<w:tr><w:tblPrEx><w:tblCellMar><w:end w:w="200"/></w:tblCellMar></w:tblPrEx>"#,
            1,
        );
    let mut package = Package::open(sample(&table), Limits::default()).unwrap();
    let styles = String::from_utf8(package.part("word/styles.xml").unwrap().to_vec()).unwrap();
    let styles = styles.replace(
        "</w:tblBorders>",
        r#"</w:tblBorders><w:tblCellMar><w:top w:w="100"/><w:left w:w="140"/></w:tblCellMar>"#,
    );
    package
        .replace("word/styles.xml", styles.into_bytes())
        .unwrap();
    let bytes = package.to_bytes().unwrap();
    let (file, mut session) = open(&bytes);
    let doc = session.model();
    let caret = Selection::caret(Position::new(doc.paragraphs()[0].id, 0));
    let edit = doc.insert_table(&caret, 1, 2, &[]).unwrap();
    session.commit(edit).unwrap();
    // В каждой колонке (3000 - 400 - 200) / 2 твипов.
    assert_eq!(session.model().tables[1].widths, [1200, 1200]);
    let (xml_after, copy) = saved(&file, &session);
    let outer = &copy.tables[0];
    assert_eq!(outer.cell_margins(0, 0).0, [400, 0, 200, 80]);
    assert_eq!(outer.cell_margins(0, 1).0, [140, 100, 200, 80]);
    assert_eq!(outer.cell_margins(1, 0).0, [140, 100, 108, 80]);
    assert_eq!(copy.tables[1].widths, [1200, 1200]);
    assert!(xml_after.contains(markup));
    assert!(session.undo());
    assert_eq!(saved(&file, &session).0, xml(&bytes));
}

#[test]
fn table_is_inserted_into_a_cell_and_removed() {
    let bytes = sample(&body(""));
    let (file, mut session) = open(&bytes);
    let insert = |session: &mut WriterSession, index: usize| {
        let document = session.model();
        let caret = Position::new(document.paragraphs()[index].id, 0);
        let values = [vec!["x".to_owned(), "y".to_owned()]];
        let edit = document.insert_table(&Selection::caret(caret), 1, 2, &values);
        session.commit(edit.unwrap()).unwrap();
    };
    insert(&mut session, 1);
    let (_, copy) = saved(&file, &session);
    assert_eq!((copy.tables.len(), copy.tables[0].nested), (2, 1));
    let place = |row, column| Place::Cell {
        table: 0,
        row,
        column,
    };
    assert_eq!(copy.tables[1].place, place(0, 1));
    assert_eq!(copy.tables[1].widths, [1392, 1392]);
    // Ячейка заканчивается абзацем, а не таблицей.
    assert_eq!(copy.paragraphs()[4].place, place(0, 1));
    assert!(copy.paragraphs()[4].is_empty());
    // Третий уровень внутри новой таблицы.
    insert(&mut session, 2);
    let (_, copy) = saved(&file, &session);
    let inner = Place::Cell {
        table: 1,
        row: 0,
        column: 0,
    };
    assert_eq!(copy.tables[2].place, inner);
    assert!(session.model().remove_table(0).is_err());
    assert!(session.model().remove_table(1).is_err());
    for table in [2, 1] {
        let edit = session.model().remove_table(table).unwrap();
        session.commit(edit).unwrap();
    }
    assert_eq!(saved(&file, &session).1.tables.len(), 1);
    while session.undo() {}
    assert_eq!(saved(&file, &session).0, xml(&bytes));
}

/// Промежутки стиля таблицы сильнее умолчаний документа, но слабее стиля
/// абзаца и прямого оформления.
#[test]
fn spacing_of_the_table_style_reaches_the_cells() {
    let own = |properties: &str| {
        format!("<w:tc><w:p><w:pPr>{properties}</w:pPr><w:r><w:t>а</w:t></w:r></w:p></w:tc>")
    };
    let direct = own("<w:spacing w:after=\"40\"/>");
    let styled = own("<w:pStyle w:val=\"Loose\"/>");
    let body = format!(
        "{TABLE}<w:tr>{}{direct}</w:tr><w:tr>{styled}{}</w:tr></w:tbl><w:p/>",
        own(""),
        own("")
    );
    let (_, session) = open(&sample(&body));
    let model = session.model();
    let formats: Vec<_> = model
        .paragraphs()
        .iter()
        .map(|own| model.paragraph_format(own))
        .collect();
    let after: Vec<_> = formats.iter().map(|own| own.space_after).collect();
    assert_eq!(after, [Some(0), Some(40), Some(300), Some(0), Some(160)]);
    let center = Some(ro_writer::Alignment::Center);
    let is_center: Vec<_> = formats.iter().map(|own| own.alignment == center).collect();
    assert_eq!(is_center, [true, true, false, false, false]);
    let single = Some(ro_writer::LineSpacing::Multiple(240));
    assert!(formats[..4].iter().all(|own| own.line == single));
}

#[test]
fn contextual_spacing_in_the_table_style_survives_an_edit_and_explicit_override() {
    let table = body("").replacen("</w:p>",r#"</w:p><w:p><w:pPr><w:contextualSpacing w:val="0"/></w:pPr><w:r><w:t>Два</w:t></w:r></w:p>"#,1);
    let mut package = Package::open(sample(&table), Limits::default()).unwrap();
    let styles = String::from_utf8(package.part("word/styles.xml").unwrap().to_vec()).unwrap();
    let styles = styles.replace(
        r#"<w:spacing w:after="0""#,
        r#"<w:contextualSpacing/><w:spacing w:after="120""#,
    );
    package
        .replace("word/styles.xml", styles.into_bytes())
        .unwrap();
    let bytes = package.to_bytes().unwrap();
    let (file, mut session) = open(&bytes);
    let doc = session.model();
    let caret = Selection::caret(Position::new(doc.paragraphs()[0].id, 0));
    session
        .commit(doc.insert_text(&caret, "Новый ").unwrap())
        .unwrap();
    let (_, copy) = saved(&file, &session);
    assert_eq!(
        copy.paragraph_format(&copy.paragraphs()[0]).contextual,
        Some(true)
    );
    assert_eq!(
        copy.paragraph_format(&copy.paragraphs()[1]).contextual,
        Some(false)
    );
    assert_eq!(
        copy.paragraph_format(&copy.paragraphs()[2]).space_after,
        Some(120)
    );
    assert_eq!(
        copy.paragraph_format(copy.paragraphs().last().unwrap())
            .contextual,
        None
    );
    assert!(session.undo());
    assert_eq!(saved(&file, &session).0, xml(&bytes));
}
