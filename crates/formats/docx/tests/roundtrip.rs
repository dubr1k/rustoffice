//! Цикл «открыть, исправить, записать, прочитать снова».

use ro_codecs::Limits;
use ro_docx::DocxFile;
use ro_i18n::Language;
use ro_opc::Package;
use ro_writer::{
    Document, FormatChange, ObjectKind, ParagraphId, Place, Position, SectionStart, Selection,
    WriterSession,
};

const BODY: &str = include_str!("data/body.xml");

fn package(body: &str) -> Vec<u8> {
    let (blank, _) = DocxFile::blank(Language::Russian).unwrap();
    let blank = blank
        .write(&DocxFile::blank(Language::Russian).unwrap().1)
        .unwrap();
    let mut package = Package::open(blank, Limits::default()).unwrap();
    let document = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:document {}><w:body>{}</w:body></w:document>",
        "xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" \
         xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" \
         xmlns:m=\"http://schemas.openxmlformats.org/officeDocument/2006/math\" \
         xmlns:w14=\"http://schemas.microsoft.com/office/word/2010/wordml\" \
         xmlns:x=\"urn:rustoffice:unknown\"",
        body.trim()
    );
    package
        .replace("word/document.xml", document.into_bytes())
        .unwrap();
    package.to_bytes().unwrap()
}

struct Opened {
    file: DocxFile,
    session: WriterSession,
    bytes: Vec<u8>,
}

fn open(body: &str) -> Opened {
    let bytes = package(body);
    let (file, document) = DocxFile::open(bytes.clone(), Limits::default()).unwrap();
    Opened {
        file,
        session: WriterSession::new(document),
        bytes,
    }
}

impl Opened {
    fn save(&self) -> (String, Document) {
        let bytes = self.file.write(self.session.model()).unwrap();
        let (_, document) = DocxFile::open(bytes.clone(), Limits::default()).unwrap();
        (document_xml(&bytes), document)
    }

    fn source(&self) -> String {
        document_xml(&self.bytes)
    }

    fn commit(
        &mut self,
        edit: impl FnOnce(&Document) -> Result<ro_writer::WriterTransaction, ro_writer::EditError>,
    ) {
        let edit = edit(self.session.model()).unwrap();
        self.session.commit(edit).unwrap();
    }

    /// Заменяет первое вхождение, как это сделал бы пользователь.
    fn type_over(&mut self, what: &str, with: &str) {
        let found = self.session.model().find(what).remove(0);
        let selection = Selection::within(found.paragraph, found.range);
        self.commit(|document| document.insert_text(&selection, with));
    }

    fn select(&self, what: &str) -> Selection {
        let found = self.session.model().find(what).remove(0);
        Selection::within(found.paragraph, found.range)
    }
}

fn document_xml(bytes: &[u8]) -> String {
    let package = Package::open(bytes.to_vec(), Limits::default()).unwrap();
    String::from_utf8(package.part("word/document.xml").unwrap().to_vec()).unwrap()
}

fn texts(document: &Document) -> Vec<String> {
    document
        .paragraphs()
        .iter()
        .map(|p| p.visible_text())
        .collect()
}

#[test]
fn word_statistics_of_mixed_scripts_in_merged_cells() {
    // Word для Mac 16.118.1, документ с объединением и двумя абзацами в одной ячейке.
    let mut opened = open(
        r#"
        <w:p><w:r><w:t>Итог</w:t></w:r></w:p>
        <w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="4000"/><w:gridCol w:w="4000"/></w:tblGrid>
        <w:tr><w:tc><w:tcPr><w:gridSpan w:val="2"/></w:tcPr>
        <w:p><w:r><w:t>日本語の文章です</w:t></w:r></w:p></w:tc></w:tr>
        <w:tr><w:tc><w:p><w:r><w:t>한글</w:t></w:r></w:p>
        <w:p><w:r><w:t>А</w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:t>&#x200B;Б</w:t></w:r></w:p></w:tc>
        <w:tc><w:p><w:r><w:t>12&#x202F;345 руб.</w:t></w:r></w:p></w:tc></w:tr>
        <w:tr><w:tc><w:p/></w:tc><w:tc><w:p><w:r><w:t>—</w:t></w:r></w:p></w:tc></w:tr>
        </w:tbl><w:p/><w:sectPr/>
        "#,
    );
    let counts = |doc: &Document| {
        let t = doc.text_statistics(None, true);
        [t.words, t.characters_no_spaces, t.characters, t.paragraphs]
    };
    let before = [14, 27, 28, 5];
    let after = [10, 28, 30, 5];
    assert_eq!(counts(opened.session.model()), before);
    opened.type_over("日本語の文章です", "Россия 日本語");
    assert_eq!(counts(opened.session.model()), after);
    assert!(opened.session.undo());
    assert_eq!(counts(opened.session.model()), before);
    assert!(opened.session.redo());
    let (xml, reopened) = opened.save();
    assert_eq!(counts(&reopened), after);
    assert_eq!(reopened.tables.len(), 1);
    assert!(xml.contains(r#"<w:gridSpan w:val="2"/>"#));
    assert!(xml.contains("&#x200B;Б"));
}

#[test]
fn reads_structure() {
    let opened = open(BODY);
    let document = opened.session.model();
    assert_eq!(
        texts(document),
        [
            "Отчёт за Июнь 2026",
            "Итого 37,5 рублей",
            "Количество",
            "3",
            "Сайт проекта, дальше текст",
            "Правка: старое новое",
            "Формула и поле",
            "Первый пункт",
            "Второй пункт",
            "",
        ]
    );
    let paragraphs = document.paragraphs();
    assert_eq!(document.heading_level(&paragraphs[0]), Some(1));
    assert_eq!(
        paragraphs[3].place,
        Place::Cell {
            table: 0,
            row: 0,
            column: 1
        }
    );
    assert_eq!(document.tables[0].columns, 2);
    // Незаданные стороны остаются такими, как в Word.
    assert_eq!(document.tables[0].margins.0, [28, 55, 108, 0]);
    assert_eq!(document.tables[0].indent, 28);
    let labels: Vec<_> = paragraphs
        .iter()
        .filter_map(|p| p.list.as_ref())
        .map(|m| &*m.label)
        .collect();
    assert_eq!(labels, ["1.", "2."]);
    let kinds: Vec<_> = paragraphs[6]
        .content
        .objects()
        .iter()
        .map(|o| (o.kind, &*o.label))
        .collect();
    assert_eq!(kinds, [(ObjectKind::Math, "x=1"), (ObjectKind::Field, "7")]);
    let links = paragraphs[4].content.runs();
    assert_eq!(links[0].format.link.as_ref().unwrap().target, "#итоги");
    let marks: Vec<_> = paragraphs[5]
        .content
        .runs()
        .iter()
        .filter_map(|r| r.format.revision.as_ref())
        .collect();
    assert_eq!(marks.len(), 2);
    assert_eq!(
        (marks[0].author.as_str(), marks[1].author.as_str()),
        ("Анна", "Борис")
    );
}

#[test]
fn markers_shading_and_edges_are_read_and_copied() {
    use ro_writer::{Fill, ParagraphEdges};
    let opened = open(
        "<w:p><w:pPr><w:pBdr><w:top w:val=\"nil\"/><w:bottom w:val=\"double\" w:sz=\"12\" w:space=\"3\" w:color=\"FF0000\"/></w:pBdr>\
         <w:shd w:val=\"pct50\" w:color=\"000000\" w:fill=\"FFFFFF\"/><w:contextualSpacing/></w:pPr>\
         <w:r><w:rPr><w:highlight w:val=\"yellow\"/></w:rPr><w:t>Маркер</w:t></w:r>\
         <w:r><w:rPr><w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"00FF00\"/></w:rPr><w:t>Фон</w:t></w:r></w:p>",
    );
    let look = |document: &Document| {
        let paragraph = &document.paragraphs()[0];
        let runs = paragraph.content.runs().iter();
        let fills: Vec<_> = runs.map(|run| run.format.fill).collect();
        (paragraph.format.clone(), fills)
    };
    let (format, fills) = look(opened.session.model());
    let color = |color| Some(Fill::Color(color));
    assert_eq!(fills, [color([255, 255, 0]), color([0, 255, 0])]);
    assert_eq!(format.fill, color([127, 127, 127]));
    assert_eq!(format.contextual, Some(true));
    let ParagraphEdges([top, left, bottom, right]) = format.edges.unwrap();
    assert_eq!((top, left, right), (None, None, None));
    let (line, space) = bottom.unwrap();
    assert_eq!(
        (line.eighths, line.color, space),
        (12, Some([255, 0, 0]), 3)
    );
    // Правка слова не трогает исходную запись.
    let mut opened = opened;
    opened.type_over("Маркер", "Метка");
    let (saved, _) = opened.save();
    assert!(saved.contains("<w:highlight w:val=\"yellow\"/>"), "{saved}");
    assert!(saved.contains("w:val=\"double\""), "{saved}");
}

#[test]
fn row_height_and_cell_look_are_read() {
    use ro_writer::{CellAlign, Fill};
    let opened = open(
        "<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w=\"900\"/><w:gridCol w:w=\"900\"/></w:tblGrid>\
         <w:tr><w:trPr><w:trHeight w:val=\"800\"/></w:trPr><w:tc><w:tcPr><w:shd w:val=\"clear\" w:fill=\"102030\"/>\
         <w:vAlign w:val=\"center\"/></w:tcPr><w:p/></w:tc><w:tc><w:p/></w:tc></w:tr></w:tbl><w:p/>",
    );
    let table = &opened.session.model().tables[0];
    assert_eq!(table.row_height(0), 800);
    assert_eq!(table.cell_look(0, 0).fill, Some(Fill::Color([16, 32, 48])));
    assert_eq!(table.cell_align(0, 0), CellAlign::Center);
    assert_eq!(table.cell_look(0, 1).fill, None);
    assert_eq!(table.cell_align(0, 1), CellAlign::Top);
}

#[test]
fn word_uses_half_a_point_without_table_style_or_margins() {
    let body = r#"<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="4000"/></w:tblGrid>
        <w:tr><w:tc><w:p><w:r><w:t>Один</w:t></w:r></w:p></w:tc></w:tr></w:tbl><w:p/>"#;
    let mut opened = open(body);
    assert_eq!(opened.session.model().tables[0].margins.0, [10, 0, 10, 0]);
    opened.type_over("Один", "Два");
    let (xml, doc) = opened.save();
    assert!(!xml.contains("tblCellMar"));
    assert_eq!(doc.tables[0].margins.0, [10, 0, 10, 0]);

    let mut package = Package::open(package(body), Limits::default()).unwrap();
    let path = "word/styles.xml";
    let styles = String::from_utf8(package.part(path).unwrap().to_vec()).unwrap();
    let styles = styles.replace(
        "</w:styles>",
        r#"<w:style w:type="table" w:default="1" w:styleId="TableNormal">
            <w:name w:val="Normal Table"/></w:style></w:styles>"#,
    );
    package.replace(path, styles.into_bytes()).unwrap();
    let (_, doc) = DocxFile::open(package.to_bytes().unwrap(), Limits::default()).unwrap();
    assert_eq!(doc.tables[0].margins.0, [108, 0, 108, 0]);
}

#[test]
fn table_alignment_is_read() {
    let table = |jc: &str| {
        let body = format!(
            "<w:tbl><w:tblPr><w:jc w:val=\"{jc}\"/></w:tblPr><w:tblGrid><w:gridCol w:w=\"900\"/></w:tblGrid>\
             <w:tr><w:tc><w:p/></w:tc></w:tr></w:tbl><w:p/>"
        );
        open(&body).session.model().tables[0].align
    };
    use ro_writer::Alignment;
    assert_eq!(table("center"), Alignment::Center);
    assert_eq!(
        (table("right"), table("end")),
        (Alignment::End, Alignment::End)
    );
    assert_eq!(table("left"), Alignment::Start);
}

#[test]
fn tables_follow_the_version_of_word_named_in_the_file() {
    let has_old_tables = |change: &dyn Fn(String) -> String| {
        let mut package = Package::open(package("<w:p/>"), Limits::default()).unwrap();
        let settings = package.part("word/settings.xml").unwrap().to_vec();
        let settings = change(String::from_utf8(settings).unwrap());
        package
            .replace("word/settings.xml", settings.into_bytes())
            .unwrap();
        let bytes = package.to_bytes().unwrap();
        let (_, document) = DocxFile::open(bytes, Limits::default()).unwrap();
        document.has_old_tables
    };
    // Новый документ верстается по правилам Word 2013.
    assert!(!has_old_tables(&|settings| settings));
    let version = "w:val=\"15\"";
    assert!(has_old_tables(&|settings| {
        assert!(settings.contains(version));
        settings.replace(version, "w:val=\"14\"")
    }));
    // Без отметки файл считается документом Word 2007.
    assert!(has_old_tables(
        &|settings| settings.replace("compatibilityMode", "other")
    ));
}

#[test]
fn paragraph_spacing_compatibility_survives_text_edit() {
    let path = "word/settings.xml";
    for (flag, expected) in [
        ("", false),
        (r#"<w:doNotUseHTMLParagraphAutoSpacing w:val="0"/>"#, false),
        ("<w:doNotUseHTMLParagraphAutoSpacing/>", true),
    ] {
        let body = "<w:p><w:r><w:t>Один</w:t></w:r></w:p>";
        let mut package = Package::open(package(body), Limits::default()).unwrap();
        let settings = String::from_utf8(package.part(path).unwrap().to_vec()).unwrap();
        let settings = settings.replace("<w:compat>", &format!("<w:compat>{flag}"));
        package.replace(path, settings.as_bytes().to_vec()).unwrap();
        let bytes = package.to_bytes().unwrap();
        let (file, document) = DocxFile::open(bytes.clone(), Limits::default()).unwrap();
        assert_eq!(document.adds_paragraph_spacing, expected);
        let mut opened = Opened {
            file,
            session: WriterSession::new(document),
            bytes,
        };
        opened.type_over("Один", "Два");
        let saved = opened.file.write(opened.session.model()).unwrap();
        let (file, doc) = DocxFile::open(saved, Limits::default()).unwrap();
        assert_eq!(doc.adds_paragraph_spacing, expected);
        assert_eq!(file.package().part(path).unwrap(), settings.as_bytes());
        assert_eq!(texts(&doc), ["Два"]);
    }
}

#[test]
fn untouched_document_keeps_every_byte() {
    let opened = open(BODY);
    assert_eq!(
        opened.file.write(opened.session.model()).unwrap(),
        opened.bytes
    );
}

#[test]
fn word_replacement_changes_one_text_node() {
    let mut opened = open(BODY);
    opened.type_over("Июнь", "Июль");
    let (xml, _) = opened.save();
    assert_eq!(xml, opened.source().replace("Июнь", "Июль"));
    opened.session.undo();
    assert_eq!(opened.save().0, opened.source());
}

#[test]
fn bold_splits_run_and_keeps_unknown_properties() {
    let mut opened = open(BODY);
    let selection = opened.select("37,5");
    opened.commit(|document| document.set_format(&selection, FormatChange::Bold(true)));
    let (xml, _) = opened.save();
    let expected = "<w:r><w:rPr><w:lang w:val=\"ru-RU\"/></w:rPr><w:t xml:space=\"preserve\">Итого </w:t></w:r>\
         <w:r><w:rPr><w:b/><w:lang w:val=\"ru-RU\"/></w:rPr><w:t>37,5</w:t></w:r>\
         <w:r><w:rPr><w:lang w:val=\"ru-RU\"/></w:rPr><w:t xml:space=\"preserve\"> рублей</w:t></w:r>";
    assert!(xml.contains(expected), "{xml}");
}

#[test]
fn accepts_one_revision_and_keeps_the_other() {
    let mut opened = open(BODY);
    opened.commit(|document| document.resolve_revision("11", true));
    let (xml, document) = opened.save();
    assert!(
        xml.contains("<w:del w:id=\"10\" w:author=\"Анна\">"),
        "{xml}"
    );
    assert!(!xml.contains("<w:ins "), "{xml}");
    assert!(xml.contains("<x:unknown a=\"1\"/>"));
    assert!(xml.contains("<m:oMath>"));
    let runs = document.paragraphs()[5].content.runs();
    assert!(
        runs.iter()
            .filter(|run| run.format.revision.is_some())
            .count()
            == 1
    );

    let mut opened = open(BODY);
    opened.commit(|document| document.resolve_revision("10", false));
    let (xml, document) = opened.save();
    assert!(!xml.contains("delText"), "{xml}");
    assert_eq!(
        document.paragraphs()[5].visible_text(),
        "Правка: старое новое"
    );
}

#[test]
fn typing_inside_revision_splits_it() {
    let mut opened = open(BODY);
    let mut selection = opened.select("новое");
    selection.anchor.offset += "но".len();
    selection.head = selection.anchor;
    opened.commit(|document| document.insert_text(&selection, "!"));
    let (xml, document) = opened.save();
    assert_eq!(
        document.paragraphs()[5].visible_text(),
        "Правка: старое но!вое"
    );
    let ids: Vec<&str> = xml
        .split("<w:ins w:id=\"")
        .skip(1)
        .map(|rest| &rest[..2])
        .collect();
    assert_eq!(ids, ["11", "12"], "{xml}");
}

#[test]
fn splits_and_joins_paragraphs() {
    let mut opened = open(BODY);
    let found = opened.session.model().find(" проекта").remove(0);
    let caret = Selection::caret(Position::new(found.paragraph, found.range.start));
    opened.commit(|document| document.insert_text(&caret, "\n"));
    let (xml, document) = opened.save();
    assert_eq!(texts(&document)[4..6], ["Сайт", " проекта, дальше текст"]);
    let second = &document.paragraphs()[5].content.runs()[0].format;
    assert!(second.link.is_some(), "ссылка сохраняется в обеих частях");
    assert_eq!(xml.matches("w:name=\"итоги\"").count(), 1);
    assert_eq!(xml.matches("paraId=\"0000AAAA\"").count(), 1);

    // Соединение возвращает исходный текст, закладка не теряется.
    let start = Position::new(opened.session.model().paragraphs()[5].id, 0);
    opened.commit(|document| document.delete_backward(&Selection::caret(start)));
    let (_, document) = opened.save();
    assert_eq!(texts(&document)[4], "Сайт проекта, дальше текст");

    let mut opened = open(BODY);
    let start = Position::new(ParagraphId(1), 0);
    opened.commit(|document| document.delete_backward(&Selection::caret(start)));
    let (xml, document) = opened.save();
    assert_eq!(texts(&document)[0], "Отчёт за Июнь 2026Итого 37,5 рублей");
    for marker in [
        "w:commentRangeStart",
        "w:commentRangeEnd",
        "w:commentReference",
    ] {
        assert_eq!(xml.matches(marker).count(), 1, "{marker}: {xml}");
    }
}

#[test]
fn style_list_and_alignment_changes() {
    let mut opened = open(BODY);
    let selection = opened.select("Итого");
    opened.commit(|document| document.set_style(&selection, Some("Heading2")));
    opened.commit(|document| document.set_alignment(&selection, ro_writer::Alignment::Center));
    opened.commit(|document| document.set_list(&selection, Some(("1", 0))));
    let (xml, document) = opened.save();
    let expected = "<w:pPr><w:pStyle w:val=\"Heading2\"/><w:keepNext/><w:numPr><w:ilvl w:val=\"0\"/><w:numId w:val=\"1\"/></w:numPr><w:jc w:val=\"center\"/></w:pPr>";
    assert!(xml.contains(expected), "{xml}");
    assert_eq!(document.paragraphs()[1].list.as_ref().unwrap().label, "•");
}

#[test]
fn empty_paragraph_receives_text() {
    let mut opened = open(BODY);
    let last = opened.session.model().paragraphs().last().unwrap().id;
    let caret = Selection::caret(Position::new(last, 0));
    opened.commit(|document| document.insert_text(&caret, "Конец <1>\tи & ещё\nновый"));
    let (xml, document) = opened.save();
    assert_eq!(document.paragraphs().last().unwrap().text(), "новый");
    assert!(
        xml.contains("<w:t>Конец &lt;1&gt;</w:t><w:tab/><w:t>и &amp; ещё</w:t>"),
        "{xml}"
    );
    let order = xml.find("новый").unwrap() < xml.find("<w:sectPr").unwrap();
    assert!(order);
}

#[test]
fn joined_paragraph_keeps_the_section_break() {
    let body = "<w:p><w:r><w:t>а</w:t></w:r></w:p>\
        <w:p><w:pPr><w:sectPr/></w:pPr><w:r><w:t>б</w:t></w:r></w:p><w:p><w:r><w:t>в</w:t></w:r></w:p>";
    let mut opened = open(body);
    let caret = Selection::caret(Position::new(ParagraphId(1), 0));
    opened.commit(|document| document.delete_backward(&caret));
    let (_, document) = opened.save();
    assert_eq!(texts(&document), ["аб", "в"]);
    assert_eq!(document.sections().count(), 2);
    assert!(document.paragraphs()[0].section.is_some());
    assert!(opened.session.undo());
    assert_eq!(opened.save().0, opened.source());
}

/// Случайные правки: каждая запись должна прочитаться так же. Проверку
/// выполняет сам `write`, здесь важно, что ни одна правка не ломает файл.
#[test]
fn random_edits_survive_saving() {
    let mut state = 0x2026_1219_u64;
    let mut random = move |limit: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % limit.max(1) as u64) as usize
    };
    let words = [
        "слово",
        " ",
        "a b",
        "\n",
        "\tтаб",
        "é",
        "😀",
        "<&>",
        "",
        "да\nнет",
    ];
    let mut applied = 0;
    for _ in 0..60 {
        let mut opened = open(BODY);
        for _ in 0..12 {
            let document = opened.session.model();
            let mut point = |near: Option<usize>| {
                let count = document.paragraphs().len();
                let index = match near {
                    Some(at) => (at + random(2)).min(count - 1),
                    None => random(count),
                };
                let paragraph = &document.paragraphs()[index];
                let offset = random(paragraph.len() + 1);
                (index, document.clamp(Position::new(paragraph.id, offset)))
            };
            let (index, anchor) = point(None);
            let (_, head) = point(Some(index));
            let selection = Selection { anchor, head };
            let edit = match random(9) {
                0 => document.delete_selection(&selection),
                1 => document.delete_backward(&Selection::caret(anchor)),
                2 => document.set_format(&selection, FormatChange::Italic(true)),
                3 => document.set_format(&selection, FormatChange::HalfPoints(30)),
                4 => document.set_style(&selection, Some("Heading3")),
                5 => document.set_list(&selection, [None, Some(("1", 1))][random(2)]),
                6 => document.resolve_revision(["10", "11"][random(2)], random(2) == 0),
                _ => document.insert_text(&selection, words[random(words.len())]),
            };
            // Запрещённые правки, например потеря формулы, отклоняет редактор.
            let Ok(edit) = edit else { continue };
            if opened.session.commit(edit).is_ok() {
                applied += 1;
                if random(4) == 0 {
                    opened.session.undo();
                }
            }
            if let Err(error) = opened.file.write(opened.session.model()) {
                panic!("{error}: {:#?}", opened.session.model().paragraphs());
            }
        }
        while opened.session.undo() {}
        assert_eq!(opened.save().0, opened.source());
    }
    assert!(applied > 300, "{applied}");
}

#[test]
fn paragraph_pagination_survives_text_edit() {
    let properties = r#"<w:keepLines/><w:widowControl w:val="0"/>"#;
    let mut opened = open(&format!(
        "<w:p><w:pPr>{properties}</w:pPr><w:r><w:t>Июнь</w:t></w:r></w:p>"
    ));
    opened.type_over("Июнь", "Июль");
    let (xml, document) = opened.save();
    assert!(xml.contains(properties));
    let format = document.paragraph_format(&document.paragraphs()[0]);
    assert_eq!(format.keep_lines, Some(true));
    assert_eq!(format.widow_control, Some(false));
}

#[test]
fn direct_pagination_overrides_inherited_style() {
    let bytes = package(
        r#"<w:p><w:pPr><w:pStyle w:val="Child"/></w:pPr></w:p>
        <w:p><w:pPr><w:pStyle w:val="Child"/><w:keepLines w:val="off"/><w:widowControl/></w:pPr></w:p>"#,
    );
    let mut package = Package::open(bytes, Limits::default()).unwrap();
    let styles = r#"<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
        <w:style w:type="paragraph" w:styleId="Base"><w:pPr><w:keepLines/><w:widowControl w:val="false"/></w:pPr></w:style>
        <w:style w:type="paragraph" w:styleId="Child"><w:basedOn w:val="Base"/></w:style></w:styles>"#;
    package
        .replace("word/styles.xml", styles.as_bytes().to_vec())
        .unwrap();
    let (_, document) = DocxFile::open(package.to_bytes().unwrap(), Limits::default()).unwrap();
    let inherited = document.paragraph_format(&document.paragraphs()[0]);
    assert_eq!(inherited.keep_lines, Some(true));
    assert_eq!(inherited.widow_control, Some(false));
    let direct = document.paragraph_format(&document.paragraphs()[1]);
    assert_eq!(direct.keep_lines, Some(false));
    assert_eq!(direct.widow_control, Some(true));
}

#[test]
fn spacing_units_and_indents_survive_edit() {
    use ro_writer::LineSpacing;
    let mut opened = open(
        r#"<w:p><w:pPr><w:spacing w:line="360" w:lineRule="exact"/><w:ind w:right="400" w:left="600" w:hanging="200"/></w:pPr><w:r><w:t>Июнь</w:t></w:r></w:p>
    <w:p><w:pPr><w:spacing w:line="360" w:lineRule="atLeast"/><w:ind w:end="120"/></w:pPr></w:p>
    <w:p><w:pPr><w:spacing w:line="360"/></w:pPr></w:p>"#,
    );
    opened.type_over("Июнь", "Июль");
    let (_, doc) = opened.save();
    let p = doc.paragraphs();
    assert_eq!(p[0].format.line, Some(LineSpacing::Exact(360)));
    assert_eq!(p[0].format.indent_end, Some(400));
    assert_eq!(p[0].format.indent_first, Some(-200));
    assert_eq!(p[1].format.line, Some(LineSpacing::AtLeast(360)));
    assert_eq!(p[1].format.indent_end, Some(120));
    assert_eq!(p[2].format.line, Some(LineSpacing::Multiple(360)));
}

#[test]
fn layout_preserves_extensions_and_reopens_fields() {
    use ro_writer::{LayoutEdit as E, LineSpacing};
    let mut file = open(
        r#"<w:p><w:pPr><w:spacing w:after="120" x:extra="ok"/><w:ind w:start="200" w:hanging="40" x:marker="keep"/></w:pPr><w:r><w:t>Один</w:t></w:r></w:p><w:p><w:r><w:t>Два</w:t></w:r></w:p><w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1134" w:bottom="1134" w:left="850" w:right="850" w:header="630" w:footer="630" w:gutter="0"/></w:sectPr>"#,
    );
    let s = file.select("Один");
    let mut paper = file.session.model().last_section.page;
    std::mem::swap(&mut paper.width, &mut paper.height);
    paper.margin_left = 1000;
    for edit in [
        E::Left(420),
        E::Right(300),
        E::First(180),
        E::Before(200),
        E::Line(LineSpacing::Exact(360)),
        E::Tab(1200),
        E::Paper(paper),
        E::Columns(2),
        E::FirstPage(true),
        E::Band(0, "Отчёт & план".into()),
        E::Band(1, "Стр. {PAGE}".into()),
        E::Band(2, "Титул".into()),
        E::Start(Some(7)),
    ] {
        file.commit(|d| d.layout_edit(&s, &edit));
    }
    let (xml, doc) = file.save();
    for token in [
        r#"x:extra="ok""#,
        r#"x:marker="keep""#,
        r#"w:header="630""#,
        r#"w:after="120""#,
    ] {
        assert!(xml.contains(token), "{xml}");
    }
    assert!(!xml.contains("w:hanging"));
    assert_eq!(doc.band(None, 1).unwrap().1.text(), "Стр. {PAGE}");
    assert_eq!(doc.last_section.page, paper);
    let (adapter, model) =
        DocxFile::open(file.file.write(&doc).unwrap(), Limits::default()).unwrap();
    let mut session = WriterSession::new(model);
    let tx = session
        .model()
        .layout_edit(&s, &E::Band(1, "{PAGE}".into()))
        .unwrap();
    session.commit(tx).unwrap();
    adapter.write(session.model()).unwrap();
    file.commit(|d| d.layout_edit(&s, &E::Section(Some(SectionStart::NextPage))));
    assert!(file.save().1.paragraphs()[0].section.is_some());
    assert!(file.session.undo());
    assert!(file.save().1.paragraphs()[0].section.is_none());
    assert!(file.session.redo());
    assert!(file.save().1.paragraphs()[0].section.is_some());
}

#[test]
fn left_tab_sets_round_trip_and_undo() {
    use ro_writer::LayoutEdit as E;
    let mut file = open(
        r#"<w:p><w:pPr><w:tabs><w:tab w:val="left" w:pos="600"/><w:tab w:val="left" w:pos="1800"/></w:tabs></w:pPr><w:r><w:t>Один</w:t><w:tab/><w:t>Два</w:t></w:r></w:p>"#,
    );
    let s = file.select("Один");
    let tabs = |file: &Opened| -> Vec<i32> {
        let saved = file.save().1;
        saved.paragraphs()[0]
            .format
            .stops()
            .map(|stop| stop.at)
            .collect()
    };
    assert_eq!(tabs(&file), [600, 1800]);
    file.commit(|d| d.layout_edit(&s, &E::MoveTab(0, 1200)));
    assert_eq!(tabs(&file), [600, 1200, 1800]);
    file.commit(|d| d.layout_edit(&s, &E::MoveTab(600, 1500)));
    assert_eq!(tabs(&file), [1200, 1500, 1800]);
    file.commit(|d| d.layout_edit(&s, &E::MoveTab(1500, 0)));
    assert_eq!(tabs(&file), [1200, 1800]);
    assert!(file.session.undo());
    assert_eq!(tabs(&file), [1200, 1500, 1800]);
    assert!(file.session.redo());
    file.commit(|d| d.layout_edit(&s, &E::Tab(0)));
    assert!(tabs(&file).is_empty());
    assert_eq!(file.save().1.paragraphs()[0].text(), "Один\tДва");
    let many = E::Tabs((1..=33).map(ro_writer::TabStop::left).collect());
    assert!(file.session.model().layout_edit(&s, &many).is_err());
}

#[test]
fn layout_protects_foreign_tabs_and_header() {
    use ro_writer::LayoutEdit as E;
    let mut opened = open(
        r#"<w:p><w:pPr><w:tabs><w:tab w:val="num" w:pos="600"/></w:tabs></w:pPr><w:r><w:t>Один</w:t></w:r></w:p>"#,
    );
    let s = opened.select("Один");
    assert!(
        opened
            .session
            .model()
            .layout_edit(&s, &E::Tab(800))
            .is_err()
    );
    opened.commit(|doc| doc.layout_edit(&s, &E::Band(0, "Текст".into())));
    let bytes = opened.file.write(opened.session.model()).unwrap();
    let mut pkg = Package::open(bytes, Limits::default()).unwrap();
    let header = String::from_utf8(pkg.part("word/header1.xml").unwrap().to_vec())
        .unwrap()
        .replace("<w:r>", "<w:r><w:rPr><w:b/></w:rPr>");
    pkg.replace("word/header1.xml", header.as_bytes().to_vec())
        .unwrap();
    let (adapter, doc) = DocxFile::open(pkg.to_bytes().unwrap(), Limits::default()).unwrap();
    // Единое оформление переживает замену текста.
    let edit = doc.layout_edit(&s, &E::Band(0, "Замена".into())).unwrap();
    let mut copy = WriterSession::new(doc.clone());
    copy.commit(edit).unwrap();
    let saved = Package::open(adapter.write(copy.model()).unwrap(), Limits::default()).unwrap();
    let saved = String::from_utf8(saved.part("word/header1.xml").unwrap().to_vec()).unwrap();
    assert!(saved.contains("<w:b/>") && saved.contains("Замена"));
    let mut session = WriterSession::new(doc);
    session
        .commit(session.model().layout_edit(&s, &E::Left(300)).unwrap())
        .unwrap();
    let bytes = adapter.write(session.model()).unwrap();
    // Вид табуляции, который программа не меняет, остаётся в файле.
    assert!(document_xml(&bytes).contains("<w:tab w:val=\"num\" w:pos=\"600\"/>"));
    assert_eq!(
        Package::open(bytes, Limits::default())
            .unwrap()
            .part("word/header1.xml")
            .unwrap(),
        header.as_bytes()
    );
}

#[test]
fn resize_table_and_picture_with_text_and_undo() {
    use ro_writer::LayoutEdit::*;
    let bytes = include_bytes!("../../../../fixtures/synthetic/W01.docx").to_vec();
    let (file, doc) = DocxFile::open(bytes.clone(), Limits::default()).unwrap();
    let mut opened = Opened {
        file,
        session: WriterSession::new(doc),
        bytes,
    };
    let left = opened.select("Показатель");
    let image = opened
        .session
        .model()
        .paragraphs()
        .iter()
        .find(|p| {
            p.content
                .objects()
                .iter()
                .any(|o| o.kind == ObjectKind::Image)
        })
        .unwrap();
    let pos = Selection::within(image.id, 0..0);
    let name = image
        .content
        .objects()
        .iter()
        .find_map(|o| o.resource.clone())
        .unwrap();
    let doc = opened.session.model();
    assert!(doc.layout_edit(&left, &ColumnWidth(5999)).is_err());
    assert!(doc.layout_edit(&left, &ImageWidth(1000)).is_err());
    assert!(doc.layout_edit(&pos, &ImageHeight(0)).is_err());
    opened.commit(|d| d.layout_edit(&left, &ColumnWidth(3600)));
    opened.commit(|d| d.layout_edit(&pos, &ImageHeight(1200)));
    assert!(opened.session.undo());
    assert!(opened.session.undo());
    assert_eq!(opened.source(), opened.save().0);
    assert!(opened.session.redo());
    assert!(opened.session.redo());
    opened.type_over("Количество", "Объём");
    let (xml, doc) = opened.save();
    assert_eq!(doc.tables[0].widths, [3600, 2400]);
    assert_eq!(doc.image_size(&pos), Some((120., 60.)));
    assert_eq!(xml.matches("cx=\"1524000\" cy=\"762000\"").count(), 2);
    assert_eq!(xml.matches("w:tcW w:w=\"3600\"").count(), 3);
    let saved = opened.file.write(&doc).unwrap();
    let (copy, _) = DocxFile::open(saved, Limits::default()).unwrap();
    assert!(copy.resource(&name).is_some());
    assert_eq!(copy.resource(&name), opened.file.resource(&name));
    let right = opened.select("Значение");
    opened.commit(|d| d.layout_edit(&right, &ColumnWidth(2800)));
    opened.commit(|d| d.layout_edit(&pos, &ImageWidth(3000)));
    let (_, doc) = opened.save();
    assert_eq!(doc.tables[0].widths, [3200, 2800]);
    assert_eq!(doc.image_size(&pos), Some((150., 75.)));
}

#[test]
fn resize_rejects_irregular_grid_and_floating_picture() {
    use ro_writer::LayoutEdit::*;
    let opened = open(
        r#"<w:tbl><w:tblGrid><w:gridCol w:w="1500"/><w:gridCol w:w="1500"/></w:tblGrid><w:tr><w:tc><w:p><w:r><w:t>A</w:t></w:r></w:p></w:tc><w:tc><w:p/></w:tc></w:tr><w:tr><w:tc><w:p/></w:tc></w:tr></w:tbl>"#,
    );
    assert!(
        opened
            .session
            .model()
            .layout_edit(&opened.select("A"), &ColumnWidth(1000))
            .is_err()
    );
    let bytes = include_bytes!("../../../../fixtures/synthetic/W01.docx").to_vec();
    let mut pkg = Package::open(bytes.clone(), Limits::default()).unwrap();
    let xml = document_xml(&bytes).replace("wp:inline", "wp:anchor");
    pkg.replace("word/document.xml", xml.clone().into_bytes())
        .unwrap();
    let (file, doc) = DocxFile::open(pkg.to_bytes().unwrap(), Limits::default()).unwrap();
    let pos = Selection::within(ParagraphId(2), 0..0);
    assert!(doc.layout_edit(&pos, &ImageWidth(2400)).is_err());
    assert_eq!(document_xml(&file.write(&doc).unwrap()), xml);
}

#[test]
fn inserted_pictures_survive_roundtrip_and_undo() {
    let png: &[u8] = include_bytes!("../../../../tools/fixtures/assets/picture.png");
    let mut opened = open("<w:p><w:r><w:t>ДоПосле</w:t></w:r></w:p>");
    let at = Position::new(ParagraphId(0), "До".len());
    let broken = opened.session.model();
    let broken = broken.insert_picture(at, png.into(), (240, 120), 9, "test");
    assert!(broken.is_err());
    for label in ["A & B", "<отчёт>"] {
        opened.commit(|doc| doc.insert_picture(at, png.into(), (240, 120), 1, label));
    }
    let bytes = opened.file.write(opened.session.model()).unwrap();
    let (file, doc) = DocxFile::open(bytes, Limits::default()).unwrap();
    let p = &doc.paragraphs()[0];
    assert_eq!(p.text(), "До\u{fffc}\u{fffc}После");
    let objects = p.content.objects();
    assert_ne!(objects[0].resource, objects[1].resource);
    for o in objects {
        assert_eq!(o.size, Some((180., 90.)));
        assert!(!o.protected_size);
        assert_eq!(file.resource(o.resource.as_ref().unwrap()), Some(png));
    }
    assert!(opened.session.undo());
    assert!(opened.session.undo());
    assert_eq!(opened.save().1.paragraphs()[0].text(), "ДоПосле");
    assert!(opened.session.redo());
    assert_eq!(opened.save().1.paragraphs()[0].content.objects().len(), 1);
}

#[test]
fn camera_pictures_turn_and_crop_without_changing_their_bytes() {
    use ro_writer::{
        LayoutEdit::{CropImage, ImageWidth, TurnImage},
        PictureLook,
    };
    let png: &[u8] = include_bytes!("../../../../tools/fixtures/assets/picture.png");
    let mut opened = open("<w:p><w:r><w:t>Снимок</w:t></w:r></w:p>");
    let at = Position::new(ParagraphId(0), "Снимок".len());
    // Размер в точках приходит уже с учётом поворота.
    opened.commit(|doc| doc.insert_picture(at, png.into(), (120, 240), 6, "A"));
    let pos = Selection::within(ParagraphId(0), 0..0);
    let saved = opened.file.write(opened.session.model()).unwrap();
    let xml = document_xml(&saved);
    assert!(xml.contains("<a:xfrm rot=\"5400000\">"));
    assert!(xml.contains("<wp:effectExtent "));

    let (file, doc) = DocxFile::open(saved.clone(), Limits::default()).unwrap();
    let mut copy = Opened {
        file,
        session: WriterSession::new(doc),
        bytes: saved,
    };
    assert_eq!(copy.session.model().image_size(&pos), Some((90., 180.)));
    copy.commit(|doc| doc.layout_edit(&pos, &CropImage([0, 50_000, 0, 0])));
    assert_eq!(copy.session.model().image_size(&pos), Some((90., 90.)));
    copy.commit(|doc| doc.layout_edit(&pos, &TurnImage(0)));
    copy.commit(|doc| doc.layout_edit(&pos, &ImageWidth(900)));
    let bytes = copy.file.write(copy.session.model()).unwrap();
    let (file, doc) = DocxFile::open(bytes, Limits::default()).unwrap();
    let look = doc.picture_look(&pos).unwrap();
    // Верх повёрнутого снимка — левый край изображения.
    let expected = PictureLook {
        crop: [50_000, 0, 0, 0],
        ..PictureLook::default()
    };
    assert_eq!(look, expected);
    assert_eq!(doc.image_size(&pos), Some((45., 45.)));
    let name = doc.paragraphs()[0].content.objects()[0].resource.as_ref();
    assert_eq!(file.resource(name.unwrap()), Some(png));
    for _ in 0..3 {
        assert!(copy.session.undo());
    }
    assert_eq!(copy.source(), copy.save().0);
}

#[test]
fn anchors_rewritten_by_word_can_be_moved() {
    use ro_writer::{
        ImageWrap::{Inline, Left, Right},
        LayoutEdit::WrapImage,
    };
    let bytes = include_bytes!("../../../../fixtures/synthetic/W01.docx").to_vec();
    let pos = Selection::within(ParagraphId(2), 0..0);
    let (file, doc) = DocxFile::open(bytes.clone(), Limits::default()).unwrap();
    let mut opened = Opened {
        file,
        session: WriterSession::new(doc),
        bytes,
    };
    opened.commit(|doc| doc.layout_edit(&pos, &WrapImage(Left)));
    let bytes = opened.file.write(opened.session.model()).unwrap();
    let own = document_xml(&bytes)
        .replace("relativeHeight=\"0\"", "relativeHeight=\"251658240\"")
        .replace(
            "<wp:align>left</wp:align>",
            "<wp:posOffset>-635</wp:posOffset>",
        )
        .replace(
            "<wp:wrapSquare",
            "<wp:effectExtent l=\"0\" t=\"0\" r=\"9525\" b=\"0\"/><wp:wrapSquare",
        );
    let mut pkg = Package::open(bytes, Limits::default()).unwrap();
    pkg.replace("word/document.xml", own.into_bytes()).unwrap();
    let (file, doc) = DocxFile::open(pkg.to_bytes().unwrap(), Limits::default()).unwrap();
    assert_eq!(doc.image_wrap(&pos), Some(Left));
    let mut session = WriterSession::new(doc);
    for mode in [Right, Inline] {
        let edit = session.model().layout_edit(&pos, &WrapImage(mode)).unwrap();
        session.commit(edit).unwrap();
        let saved = file.write(session.model()).unwrap();
        let (_, doc) = DocxFile::open(saved.clone(), Limits::default()).unwrap();
        assert_eq!(doc.image_wrap(&pos), Some(mode));
        let xml = document_xml(&saved);
        assert!(xml.contains("r=\"9525\""));
        assert_eq!(xml.contains("251658240"), mode == Right);
    }
}

#[test]
fn picture_wrap_preserves_resources_and_rejects_foreign_anchors() {
    use ro_writer::{
        ImageWrap::*,
        LayoutEdit::{ImageWidth, WrapImage},
    };
    let mut bytes = include_bytes!("../../../../fixtures/synthetic/W01.docx").to_vec();
    let pos = Selection::within(ParagraphId(2), 0..0);
    for mode in [Left, Right, Inline] {
        let (file, doc) = DocxFile::open(bytes.clone(), Limits::default()).unwrap();
        let mut opened = Opened {
            file,
            session: WriterSession::new(doc),
            bytes,
        };
        opened.commit(|doc| doc.layout_edit(&pos, &WrapImage(mode)));
        assert!(opened.session.undo());
        assert_eq!(opened.source(), opened.save().0);
        assert!(opened.session.redo());
        opened.commit(|doc| doc.layout_edit(&pos, &ImageWidth(2400)));
        bytes = opened.file.write(opened.session.model()).unwrap();
        let (copy, model) = DocxFile::open(bytes.clone(), Limits::default()).unwrap();
        assert_eq!(model.image_wrap(&pos), Some(mode));
        assert_eq!(model.image_size(&pos), Some((120., 60.)));
        let name = model.paragraphs()[2].content.objects()[0]
            .resource
            .as_ref()
            .unwrap();
        assert_eq!(copy.resource(name), opened.file.resource(name));
        let xml = document_xml(&bytes);
        assert_eq!(xml.contains("<wp:wrapSquare"), mode != Inline);
        if mode != Inline {
            let mut pkg = Package::open(bytes.clone(), Limits::default()).unwrap();
            let custom = xml.replace("relativeFrom=\"paragraph\"", "relativeFrom=\"page\"");
            pkg.replace("word/document.xml", custom.clone().into_bytes())
                .unwrap();
            let (protected, doc) =
                DocxFile::open(pkg.to_bytes().unwrap(), Limits::default()).unwrap();
            assert!(doc.layout_edit(&pos, &WrapImage(Inline)).is_err());
            assert_eq!(document_xml(&protected.write(&doc).unwrap()), custom);
        }
    }
}

#[test]
fn original_section_layout_survives_text_edits() {
    let mut file = open(
        r#"<w:p><w:pPr><w:sectPr><w:type w:val="nextPage"/><w:pgSz w:w="9000" w:h="6000"/><w:pgMar w:left="500" w:top="400" w:right="600" w:bottom="800"/><w:cols w:num="2" w:space="300"/></w:sectPr></w:pPr><w:r><w:t>Начало</w:t></w:r></w:p>
    <w:p><w:pPr><w:sectPr><w:pgSz w:w="8000" w:h="10000"/><w:cols w:num="2" w:equalWidth="0"/></w:sectPr></w:pPr><w:r><w:t>Середина</w:t></w:r></w:p>
    <w:p><w:r><w:t>Конец</w:t></w:r></w:p><w:sectPr><w:pgSz w:w="12000" w:h="16000"/><w:cols w:num="3"/></w:sectPr>"#,
    );
    let doc = file.session.model();
    let first = doc.section_at(ParagraphId(0));
    assert_eq!((first.columns.count, first.columns.gap), (2, 300));
    assert_eq!(
        first.page,
        ro_writer::PageSetup {
            width: 9000,
            height: 6000,
            margin_left: 500,
            margin_top: 400,
            margin_right: 600,
            margin_bottom: 800,
            ..Default::default()
        }
    );
    let middle = doc.section_at(ParagraphId(1));
    assert_eq!((middle.page.width, middle.columns.count), (8000, 2));
    let last = doc.section_at(ParagraphId(2));
    assert_eq!((last.page.width, last.columns.count), (12000, 3));
    file.type_over("Начало", "Глава");
    let (xml, reopened) = file.save();
    assert_eq!(xml, file.source().replace("Начало", "Глава"));
    assert!(reopened.sections().eq(file.session.model().sections()));
    assert!(file.session.undo());
    assert_eq!(file.save().0, file.source());
}

#[test]
fn continuous_break_belongs_to_the_following_section() {
    let mut file = open(
        r#"<w:p><w:pPr><w:sectPr><w:cols w:num="1"/></w:sectPr></w:pPr><w:r><w:t>Начало</w:t></w:r></w:p>
    <w:p><w:pPr><w:sectPr><w:type w:val="continuous"/><w:cols w:num="2"/></w:sectPr></w:pPr><w:r><w:t>Колонки</w:t></w:r></w:p>
    <w:p><w:r><w:t>Конец</w:t></w:r></w:p><w:sectPr><w:type w:val="continuous"/></w:sectPr>"#,
    );
    let doc = file.session.model();
    let start = |n| doc.section_at(ParagraphId(n)).start;
    assert_eq!(start(0), SectionStart::NextPage);
    assert_eq!(start(1), SectionStart::Continuous);
    assert_eq!(start(2), SectionStart::Continuous);
    file.type_over("Колонки", "Две колонки");
    let (xml, reopened) = file.save();
    assert_eq!(xml, file.source().replace("Колонки", "Две колонки"));
    assert!(reopened.sections().eq(file.session.model().sections()));
    assert!(file.session.undo());
    assert_eq!(file.save().0, file.source());
}

#[test]
fn created_continuous_sections_roundtrip_and_undo() {
    use ro_writer::LayoutEdit as E;
    let mut file = open(
        r#"<w:p><w:r><w:t>Один</w:t></w:r></w:p>
    <w:p><w:r><w:t>Два</w:t></w:r></w:p><w:p><w:r><w:t>Три</w:t></w:r></w:p>
    <w:p><w:r><w:t>Итог</w:t></w:r></w:p><w:sectPr><w:type w:val="nextPage" x:hint="важно"/><w:pgNumType w:start="5"/></w:sectPr>"#,
    );
    let at = |n| Selection::caret(Position::new(ParagraphId(n), 0));
    for n in [2, 0, 1] {
        file.commit(|d| {
            d.layout_edit(
                &at(n),
                &E::Section(Some(match n {
                    1 => SectionStart::NextPage,
                    _ => SectionStart::Continuous,
                })),
            )
        });
    }
    let (xml, doc) = file.save();
    assert_eq!(xml.matches("w:val=\"continuous\"").count(), 2);
    assert_eq!(xml.matches("<w:pgNumType").count(), 1);
    assert_eq!(doc.section_at(ParagraphId(0)).number, Some(5));
    assert!(xml.contains(r#"x:hint="важно""#));
    for n in 0..4 {
        let id = ParagraphId(n);
        let starts = [&doc, file.session.model()].map(|doc| doc.section_at(id).start);
        let is_continuous = n == 1 || n == 3;
        assert_eq!(
            starts.map(|s| s == SectionStart::Continuous),
            [is_continuous; 2]
        );
        let after = doc.break_after(id) == Some(SectionStart::Continuous);
        assert_eq!(after, n == 0 || n == 2);
    }
    assert!(doc.layout_edit(&at(0), &E::Section(None)).is_ok());
    assert!(
        file.session
            .model()
            .layout_edit(&at(0), &E::Section(Some(SectionStart::Continuous)))
            .unwrap()
            .operations
            .is_empty()
    );
    file.commit(|d| d.layout_edit(&at(0), &E::Section(None)));
    assert_eq!(file.save().0.matches("w:val=\"continuous\"").count(), 1);
    assert!(file.session.undo());
    assert_eq!(file.save().0, xml);
    for _ in 0..3 {
        assert!(file.session.undo());
    }
    assert_eq!(file.file.write(file.session.model()).unwrap(), file.bytes);
    for _ in 0..3 {
        assert!(file.session.redo());
    }
    assert_eq!(file.save().0, xml);
}

#[test]
fn continuous_break_handles_empty_section_and_keeps_header() {
    use ro_writer::LayoutEdit as E;
    for end in [
        "",
        "<w:sectPr/>",
        "<w:sectPr><w:pgSz w:w=\"10000\" w:h=\"13000\"/></w:sectPr>",
    ] {
        let mut file = open(&format!(
            "<w:p><w:r><w:t>А</w:t></w:r></w:p><w:p><w:r><w:t>Б</w:t></w:r></w:p>{end}"
        ));
        let at = Selection::caret(Position::new(ParagraphId(0), 0));
        let put = |start| E::Section(Some(start));
        file.commit(|d| d.layout_edit(&at, &put(SectionStart::Continuous)));
        let (_, doc) = file.save();
        assert_eq!(doc.last_section.start, SectionStart::Continuous);
        file.commit(|d| d.layout_edit(&at, &put(SectionStart::NextPage)));
        assert_eq!(file.save().1.last_section.start, SectionStart::NextPage);
        assert!(file.session.undo());
        file.commit(|d| d.layout_edit(&at, &E::Band(0, "Тест {PAGE}".into())));
        let (xml, doc) = file.save();
        assert_eq!(doc.last_section.start, SectionStart::Continuous);
        assert_eq!(doc.band(None, 0).unwrap().1.text(), "Тест {PAGE}");
        assert_eq!(xml.matches("headerReference").count(), 1);
    }
}

#[test]
fn original_sections_change_in_place() {
    use ro_writer::{Column, LayoutEdit as E};
    let mut file = open(
        r#"<w:p><w:pPr><w:sectPr x:rsid="1"><w:pgSz w:w="9000" w:h="6000" x:code="9"/><w:pgNumType w:fmt="lowerRoman" w:start="3"/><w:cols w:num="2" w:sep="1"/><w:vAlign w:val="center"/></w:sectPr></w:pPr><w:r><w:t>Начало</w:t></w:r></w:p>
    <w:p><w:r><w:t>Конец</w:t></w:r></w:p><w:sectPr><w:type w:val="evenPage"/><w:pgSz w:w="12000" w:h="16000"/></w:sectPr>"#,
    );
    let first = file.select("Начало");
    let last = file.select("Конец");
    let own = vec![
        Column {
            width: 3000,
            gap: 400,
        },
        Column {
            width: 2000,
            gap: 0,
        },
    ];
    for (at, edit) in [
        (&first, E::OwnColumns(own.clone())),
        (&first, E::Start(None)),
        (&last, E::Columns(2)),
        (&last, E::Band(1, "Лист {PAGE}".into())),
    ] {
        file.commit(|d| d.layout_edit(at, &edit));
    }
    let (xml, doc) = file.save();
    for token in [
        r#"x:rsid="1""#,
        r#"x:code="9""#,
        r#"w:fmt="lowerRoman""#,
        r#"w:sep="1""#,
        r#"<w:vAlign w:val="center"/>"#,
        r#"w:val="evenPage""#,
    ] {
        assert!(xml.contains(token), "{xml}");
    }
    assert!(!xml.contains("w:start="));
    let known: Vec<_> = doc.sections().map(|(_, section)| section).collect();
    assert_eq!(known[0].columns.own, own);
    assert_eq!(known[1].columns.count, 2);
    assert_eq!(known[1].start, SectionStart::EvenPage);
    // Колонтитула не было ни у кого, поэтому он общий для всех разделов.
    assert!(known[0].bands[1].is_some() && known[1].bands[1].is_none());
    file.commit(|d| d.layout_edit(&first, &E::Section(None)));
    let (_, doc) = file.save();
    assert_eq!(doc.sections().count(), 1);
    assert_eq!(doc.last_section.page.width, 12000);
    assert_eq!(doc.last_section.start, SectionStart::NextPage);
    assert_eq!(doc.band(None, 1).unwrap().1.text(), "Лист {PAGE}");
    while file.session.undo() {}
    assert_eq!(file.save().0, file.source());
}

#[test]
fn section_break_follows_the_last_part_of_a_split_paragraph() {
    let mut file = open(
        r#"<w:p><w:pPr><w:sectPr><w:pgSz w:w="9000" w:h="6000"/></w:sectPr></w:pPr><w:r><w:t>Начало</w:t></w:r></w:p><w:p><w:r><w:t>Конец</w:t></w:r></w:p>"#,
    );
    file.type_over("ало", "\nало");
    let (_, doc) = file.save();
    assert!(doc.paragraphs()[0].section.is_none());
    assert_eq!(doc.section_at(doc.paragraphs()[0].id).page.width, 9000);
    let end = doc.paragraphs()[1].section.as_ref().unwrap();
    assert_eq!(end.page.width, 9000);
    assert!(file.session.undo());
    assert_eq!(file.save().0, file.source());
}

#[test]
fn a_missing_heading_style_is_added_with_the_first_heading() {
    let styles = r#"<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:style w:type="paragraph" w:default="1" w:styleId="a"><w:name w:val="Normal"/></w:style></w:styles>"#;
    let mut package = Package::open(package(BODY), Limits::default()).unwrap();
    package
        .replace("word/styles.xml", styles.as_bytes().to_vec())
        .unwrap();
    let limits = Limits::default();
    let (file, document) = DocxFile::open(package.to_bytes().unwrap(), limits).unwrap();
    assert!(document.heading_style(2).is_none());
    let mut session = WriterSession::new(document);
    let id = session.model().paragraphs()[0].id;
    let selection = Selection::caret(Position::new(id, 0));
    let edit = session.model().set_heading(&selection, 2).unwrap();
    session.commit(edit).unwrap();
    let bytes = file.write(session.model()).unwrap();
    let written = Package::open(bytes.clone(), limits).unwrap();
    let written = std::str::from_utf8(written.part("word/styles.xml").unwrap()).unwrap();
    assert!(written.contains("<w:outlineLvl w:val=\"1\"/>"), "{written}");
    let (_, again) = DocxFile::open(bytes, limits).unwrap();
    assert_eq!(again.heading_level(&again.paragraphs()[0]), Some(2));
    assert_eq!(again.heading_style(2).unwrap().name, "heading 2");
    // Абзац и стиль возвращаются вместе.
    assert!(session.undo());
    assert!(session.model().heading_style(2).is_none());
}

#[test]
fn crop_targets_only_the_selected_picture_in_a_pair() {
    let png: &[u8] = include_bytes!("../../../../tools/fixtures/assets/picture.png");
    let mut opened = open("<w:p/>");
    let at = Position::new(ParagraphId(0), 0);
    for label in ["A", "B"] {
        opened.commit(|doc| doc.insert_picture(at, png.into(), (240, 120), 1, label));
    }
    assert!(
        opened
            .session
            .model()
            .picture_look(&Selection::caret(at))
            .is_none()
    );
    let n = ro_writer::OBJECT.len_utf8();
    let second = Selection::within(ParagraphId(0), n..2 * n);
    let crop = [12000, 0, 0, 0];
    opened.commit(|doc| doc.layout_edit(&second, &ro_writer::LayoutEdit::CropImage(crop)));
    let (_, doc) = opened.save();
    let objects = doc.paragraphs()[0].content.objects();
    assert_eq!(objects[0].look.crop, [0; 4]);
    assert_eq!(objects[1].look.crop, crop);
    assert!(opened.session.undo());
    assert_eq!(
        opened.session.model().picture_look(&second).unwrap().crop,
        [0; 4]
    );
}

#[test]
fn replacing_second_picture_with_shared_relationship_preserves_first() {
    use ro_writer::shapes::PictureFit;
    let old: &[u8] = include_bytes!("../../../../tools/fixtures/assets/picture.png");
    let new: &[u8] = include_bytes!("../../../../tools/fixtures/assets/scan-en.png");
    let mut opened = open("<w:p/>");
    for label in ["two", "one"] {
        opened.commit(|doc| {
            doc.insert_picture(
                Position::new(ParagraphId(0), 0),
                old.into(),
                (240, 120),
                1,
                label,
            )
        });
    }
    let bytes = opened.file.write(opened.session.model()).unwrap();
    let mut pkg = Package::open(bytes, Limits::default()).unwrap();
    let xml = pkg.xml("word/document.xml").unwrap();
    let links: Vec<_> = xml
        .descendants_named(xml.root(), ro_opc::ns::DRAWING, "blip")
        .map(|n| {
            xml.attribute_ns(n, ro_opc::ns::REL, "embed")
                .unwrap()
                .into_owned()
        })
        .collect();
    let mut patch = ro_codecs::Patch::new();
    let second = xml
        .descendants_named(xml.root(), ro_opc::ns::DRAWING, "blip")
        .nth(1)
        .unwrap();
    let attr = xml
        .attributes(second)
        .into_iter()
        .find(|a| a.local == "embed")
        .unwrap();
    patch.replace(attr.value_range, links[0].clone());
    pkg.patch("word/document.xml", patch).unwrap();
    let (file, doc) = DocxFile::open(pkg.to_bytes().unwrap(), Limits::default()).unwrap();
    let mut session = WriterSession::new(doc);
    let at = Selection::within(ParagraphId(0), 3..6);
    let edit = session
        .model()
        .replace_picture(&at, new.into(), (1240, 1754), PictureFit::Fit)
        .unwrap();
    session.commit(edit).unwrap();
    assert!(session.undo());
    let objects = session.model().paragraphs()[0].content.objects();
    assert_eq!(objects[0].resource, objects[1].resource);
    assert!(session.redo());
    let bytes = file.write(session.model()).unwrap();
    let (file, doc) = DocxFile::open(bytes, Limits::default()).unwrap();
    let objects = doc.paragraphs()[0].content.objects();
    for (i, expected, label) in [(0, old, "one"), (1, new, "two")] {
        assert_eq!(
            file.resource(objects[i].resource.as_deref().unwrap()),
            Some(expected)
        );
        assert_eq!(objects[i].label, label);
        assert_eq!(objects[i].size, Some((180., 90.)));
    }
    assert!(objects[1].look.crop[0] < 0);
}

#[test]
fn picture_correction_roundtrip_and_reset_keep_png() {
    use ro_writer::{LayoutEdit::CorrectImage, shapes::Correction};
    let png: &[u8] = include_bytes!("../../../../tools/fixtures/assets/picture.png");
    let mut opened = open("<w:p/>");
    opened.commit(|doc| {
        doc.insert_picture(
            Position::new(ParagraphId(0), 0),
            png.into(),
            (240, 120),
            1,
            "Photo",
        )
    });
    let pos = Selection::within(ParagraphId(0), 0..0);
    for value in [
        Correction {
            brightness: 12345,
            contrast: -4500,
        },
        Correction {
            brightness: 0,
            contrast: 20000,
        },
        Correction::default(),
    ] {
        opened.commit(|doc| doc.layout_edit(&pos, &CorrectImage(value)));
        assert!(opened.session.undo());
        assert!(opened.session.redo());
        let bytes = opened.file.write(opened.session.model()).unwrap();
        assert_eq!(
            document_xml(&bytes).matches("<a:lum ").count(),
            usize::from(value != Correction::default())
        );
        let (file, doc) = DocxFile::open(bytes.clone(), Limits::default()).unwrap();
        let image = &doc.paragraphs()[0].content.objects()[0];
        assert_eq!(image.look.correction, value);
        assert_eq!(file.resource(image.resource.as_deref().unwrap()), Some(png));
        opened = Opened {
            file,
            session: WriterSession::new(doc),
            bytes,
        };
    }
}

#[test]
fn automatic_spacing_is_independent_on_each_side_and_can_be_reset() {
    use ro_writer::LayoutEdit as E;
    let mut file = open(
        r#"<w:p><w:pPr><w:spacing w:before="300" w:beforeAutospacing="on" w:after="40" w:afterAutospacing="off" w:line="240" x:extra="ok"/></w:pPr><w:r><w:t>Один</w:t></w:r></w:p>"#,
    );
    let s = file.select("Один");
    let own = &file.session.model().paragraphs()[0].format;
    assert_eq!((own.auto_before, own.auto_after), (Some(true), Some(false)));
    file.commit(|d| d.layout_edit(&s, &E::Before(0)));
    let (xml, doc) = file.save();
    assert!(xml.contains(r#"w:beforeAutospacing="0""#));
    assert!(xml.contains(r#"w:afterAutospacing="off""#));
    let own = &doc.paragraphs()[0].format;
    assert_eq!((own.space_before, own.auto_before), (Some(0), Some(false)));
    assert!(file.session.undo());
    assert_eq!(file.save().0, file.source());
    assert!(file.session.redo());
    file.commit(|d| d.layout_edit(&s, &E::AutoAfter));
    file.commit(|d| d.layout_edit(&s, &E::InheritBefore));
    let (xml, doc) = file.save();
    assert!(!xml.contains("w:before"));
    assert!(xml.contains(r#"w:line="240""#));
    assert!(xml.contains(r#"x:extra="ok""#));
    let own = &doc.paragraphs()[0].format;
    assert_eq!((own.auto_before, own.space_before), (None, None));
    assert_eq!((own.auto_after, own.space_after), (Some(true), None));
}
