//! Поля и закладки: чтение, правка на месте и запись новых.

use ro_codecs::Limits;
use ro_docx::DocxFile;
use ro_i18n::Language;
use ro_opc::Package;
use ro_writer::{
    Authors, Caption, ContentsKind, Document, FieldPart, IndexMark, Position, Selection, Source,
    SourceEdit, SourceField, SourceKind, SourceStyle, WriterSession,
};

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";

fn open(body: &str) -> (DocxFile, WriterSession) {
    let (blank, document) = DocxFile::blank(Language::Russian).unwrap();
    let blank = blank.write(&document).unwrap();
    let mut package = Package::open(blank, Limits::default()).unwrap();
    let xml = format!("<w:document xmlns:w=\"{W}\"><w:body>{body}</w:body></w:document>");
    package
        .replace("word/document.xml", xml.into_bytes())
        .unwrap();
    let bytes = package.to_bytes().unwrap();
    let (file, document) = DocxFile::open(bytes, Limits::default()).unwrap();
    (file, WriterSession::new(document))
}

fn save(file: &DocxFile, session: &WriterSession) -> (String, Document) {
    let bytes = file.write(session.model()).unwrap();
    let package = Package::open(bytes.clone(), Limits::default()).unwrap();
    let xml = package.part("word/document.xml").unwrap().to_vec();
    let (_, document) = DocxFile::open(bytes, Limits::default()).unwrap();
    (String::from_utf8(xml).unwrap(), document)
}

const MARK: &str = "<w:p><w:bookmarkStart w:id=\"4\" w:name=\"итог\"/><w:r><w:t>Сто</w:t></w:r>\
    <w:bookmarkEnd w:id=\"4\"/><w:r><w:t xml:space=\"preserve\"> рублей</w:t></w:r></w:p>";

#[test]
fn a_reference_follows_the_bookmarked_text() {
    let field = "<w:p><w:r><w:fldChar w:fldCharType=\"begin\"/></w:r>\
        <w:r><w:instrText xml:space=\"preserve\"> REF итог \\h </w:instrText></w:r>\
        <w:r><w:fldChar w:fldCharType=\"separate\"/></w:r>\
        <w:r><w:rPr><w:b/></w:rPr><w:t>старое</w:t></w:r>\
        <w:r><w:fldChar w:fldCharType=\"end\"/></w:r></w:p>";
    let (file, mut session) = open(&format!("{MARK}{field}"));
    let known = session.model().bookmark("итог").unwrap();
    assert_eq!((known.from.offset, known.to.offset), (0, "Сто".len()));
    let edit = session.model().refresh_fields().unwrap();
    session.commit(edit).unwrap();
    let (xml, copy) = save(&file, &session);
    assert!(xml.contains("REF итог \\h") && !xml.contains("старое"));
    let field = &copy.paragraphs()[1].content;
    assert_eq!(field.objects()[0].label, "Сто");
    assert_eq!(field.runs()[0].format.bold, Some(true));
}

#[test]
fn bookmarks_are_added_moved_and_removed() {
    let (file, mut session) = open(MARK);
    let id = session.model().paragraphs()[0].id;
    let word = "Сто ".len().."Сто рублей".len();
    let place = Selection::within(id, word.clone());
    for name in ["новая", "итог"] {
        let edit = session.model().set_bookmark(&place, name).unwrap();
        session.commit(edit).unwrap();
    }
    let (xml, copy) = save(&file, &session);
    assert_eq!(xml.matches("bookmarkStart").count(), 2);
    let own = copy.bookmark("итог").unwrap();
    assert_eq!(own.from.offset..own.to.offset, word);
    for name in ["новая", "итог"] {
        let edit = session.model().remove_bookmark(name).unwrap();
        session.commit(edit).unwrap();
    }
    assert!(!save(&file, &session).0.contains("bookmark"));
}

#[test]
fn a_field_of_several_paragraphs_is_removed_as_a_whole() {
    let body = "<w:p><w:r><w:fldChar w:fldCharType=\"begin\"/></w:r>\
        <w:r><w:instrText>TOC \\o</w:instrText></w:r>\
        <w:r><w:fldChar w:fldCharType=\"separate\"/></w:r><w:r><w:t>Глава</w:t></w:r></w:p>\
        <w:p><w:r><w:t>Вывод</w:t></w:r><w:r><w:fldChar w:fldCharType=\"end\"/></w:r></w:p>\
        <w:p><w:r><w:t>Текст</w:t></w:r></w:p>";
    let (file, mut session) = open(body);
    let model = session.model();
    let first = &model.paragraphs()[0];
    let edge = first.content.objects()[0].field.clone().unwrap();
    assert_eq!(
        (edge.part, edge.code.as_str()),
        (FieldPart::Open, "TOC \\o")
    );
    let start = Position::new(first.id, 0);
    let half = Selection {
        anchor: start,
        head: Position::new(first.id, first.len()),
    };
    assert!(model.delete_selection(&half).is_err());
    let last = &model.paragraphs()[1];
    let whole = Selection {
        anchor: start,
        head: Position::new(last.id, last.len()),
    };
    let edit = model.delete_selection(&whole).unwrap();
    session.commit(edit).unwrap();
    let (xml, copy) = save(&file, &session);
    assert!(!xml.contains("fldChar") && copy.paragraphs().len() == 2);
}

#[test]
fn a_new_field_is_read_back() {
    let (file, mut session) = open(MARK);
    let id = session.model().paragraphs()[0].id;
    let end = session.model().paragraphs()[0].len();
    let place = Selection::caret(Position::new(id, end));
    let edit = session.model().insert_field(&place, "REF итог \\* Upper");
    session.commit(edit.unwrap()).unwrap();
    let (_, copy) = save(&file, &session);
    let object = &copy.paragraphs()[0].content.objects()[0];
    assert_eq!(
        (object.code(), object.label.as_str()),
        (Some("REF итог \\* Upper"), "СТО")
    );
}

#[test]
fn contents_and_captions_are_written_and_updated() {
    let body = "<w:p><w:pPr><w:pStyle w:val=\"Heading1\"/></w:pPr><w:r><w:t>Глава</w:t></w:r></w:p>\
        <w:p><w:r><w:t>Снимок</w:t></w:r></w:p>";
    let (file, mut session) = open(body);
    let start = Selection::caret(Position::new(session.model().paragraphs()[0].id, 0));
    let picture = Selection::caret(Position::new(session.model().paragraphs()[1].id, 0));
    let caption = Caption {
        label: "Рисунок".into(),
        text: "Дом".into(),
        is_above: false,
    };
    let edit = session.model().insert_caption(&picture, &caption);
    session.commit(edit.unwrap()).unwrap();
    for kind in [
        ContentsKind::Captions("Рисунок".into()),
        ContentsKind::Headings(3),
    ] {
        let edit = session.model().insert_contents(&start, &kind).unwrap();
        session.commit(edit).unwrap();
    }
    let (xml, copy) = save(&file, &session);
    assert!(xml.contains("TOC \\h \\z \\c \"Рисунок\"") && xml.contains("w:anchor=\"_Toc"));
    let lines: Vec<String> = copy
        .paragraphs()
        .iter()
        .map(|own| own.content.line().trim().to_owned())
        .collect();
    assert!(lines.contains(&"Рисунок 1 — Дом".to_owned()));
    assert_eq!(lines.iter().filter(|line| *line == "Глава").count(), 2);
    // Готовое оглавление повторный пересчёт не меняет.
    assert!(copy.refresh_fields().unwrap().operations.is_empty());
}

#[test]
fn an_index_in_columns_is_written_and_read() {
    let (file, mut session) =
        open("<w:p><w:r><w:t>Склад полон</w:t></w:r></w:p><w:p><w:r><w:t>Конец</w:t></w:r></w:p>");
    let place = |session: &WriterSession, index: usize| {
        Selection::caret(Position::new(session.model().paragraphs()[index].id, 0))
    };
    let mark = IndexMark {
        text: "Склад:запас".into(),
        is_everywhere: false,
    };
    let edit = session.model().mark_index(&place(&session, 0), &mark);
    session.commit(edit.unwrap()).unwrap();
    let edit = session.model().insert_index(&place(&session, 1), 2);
    session.commit(edit.unwrap()).unwrap();
    let (xml, copy) = save(&file, &session);
    assert!(xml.contains("XE \"Склад:запас\"") && xml.contains("INDEX \\h"));
    assert_eq!(copy.sections().count(), 3);
    let lines = copy.paragraphs().iter().map(|own| own.content.line());
    assert!(lines.collect::<Vec<_>>().contains(&"запас".to_owned()));
    assert!(copy.refresh_fields().unwrap().operations.is_empty());
}

#[test]
fn sources_are_written_to_their_own_part() {
    let (file, mut session) = open("<w:p><w:r><w:t>Текст</w:t></w:r></w:p>");
    let mut source = Source {
        tag: "Ива20".into(),
        kind: SourceKind::Article,
        authors: Authors::parse("Иванов И. И."),
        ..Source::default()
    };
    source.set(SourceField::Title, "Склад & сбыт");
    source.set(SourceField::Container, "Логистика");
    source.set(SourceField::Edition, "3");
    source.set(SourceField::Doi, "10.1234/AB");
    source.set(SourceField::Isbn, "978-0-306-40615-7");
    source.set(SourceField::Accessed, "7.5.2026");
    let edits = [
        SourceEdit::Put(Box::new(source)),
        SourceEdit::Style(SourceStyle::Gost),
    ];
    for edit in edits {
        let edit = session.model().edit_sources(&edit).unwrap();
        session.commit(edit).unwrap();
    }
    let start = Selection::caret(Position::new(session.model().paragraphs()[0].id, 0));
    let edit = session.model().insert_bibliography(&start).unwrap();
    session.commit(edit).unwrap();
    let edit = session.model().insert_citation(&start, "Ива20", "5");
    session.commit(edit.unwrap()).unwrap();
    let bytes = file.write(session.model()).unwrap();
    let body = session
        .model()
        .paragraphs()
        .iter()
        .map(|p| p.text())
        .collect::<String>();
    for value in ["10.1234/AB", "978-0-306-40615-7"] {
        assert!(body.contains(value));
    }
    // Правка прочитанного источника меняет только его поле.
    let (file, document) = DocxFile::open(bytes, Limits::default()).unwrap();
    let mut session = WriterSession::new(document);
    let mut source = session.model().sources.items[0].clone();
    source.set(SourceField::Year, "2020");
    let edit = SourceEdit::Put(Box::new(source));
    let edit = session.model().edit_sources(&edit).unwrap();
    session.commit(edit).unwrap();
    let bytes = file.write(session.model()).unwrap();
    let package = Package::open(bytes, Limits::default()).unwrap();
    let xml = package.part("customXml/item1.xml").unwrap().to_vec();
    let xml = String::from_utf8(xml).unwrap();
    assert!(xml.contains("<b:Year>2020</b:Year>") && xml.contains("Склад &amp; сбыт"));
    assert!(xml.contains("<b:Edition>3</b:Edition>"));
    assert!(xml.contains("<b:DOI>10.1234/AB</b:DOI>"));
    assert!(xml.contains("<b:StandardNumber>978-0-306-40615-7</b:StandardNumber>"));
    assert!(xml.contains("<b:DayAccessed>07</b:DayAccessed>"));
}

#[test]
fn bibliography_collects_cited_notes_once_and_keeps_links_after_reopening() {
    use ro_writer::NoteKind::{Endnote, Footnote};
    let (file, mut session) = open("<w:p><w:r><w:t>Текст</w:t></w:r></w:p><w:p/>");
    for (tag, title) in [("A", "Исследование"), ("B", "Не цитировали")] {
        let mut source = Source {
            tag: tag.into(),
            authors: Authors::parse("Иванов И. И."),
            ..Source::default()
        };
        source.set(SourceField::Title, title);
        source.set(SourceField::Year, "2020");
        let edit = session
            .model()
            .edit_sources(&SourceEdit::Put(Box::new(source)))
            .unwrap();
        session.commit(edit).unwrap();
    }
    let edit = session
        .model()
        .edit_sources(&SourceEdit::CitedOnly(true))
        .unwrap();
    session.commit(edit).unwrap();
    let at = |i: usize| Selection::caret(Position::new(session.model().paragraphs()[i].id, 0));
    let (body, end) = (at(0usize), at(1));
    session
        .commit(session.model().insert_bibliography(&end).unwrap())
        .unwrap();
    for kind in [Footnote, Endnote] {
        let edit = session
            .model()
            .insert_citation_note(&body, kind, "a", "17")
            .unwrap();
        session.commit(edit).unwrap();
    }
    assert!(session.undo());
    assert_eq!(session.model().notes.len(), 1);
    assert!(session.redo());
    assert!(
        session
            .model()
            .edit_sources(&SourceEdit::Remove("A".into()))
            .is_err()
    );
    let bytes = file.write(session.model()).unwrap();
    let (file, document) = DocxFile::open(bytes, Limits::default()).unwrap();
    assert!(document.sources.cited_only);
    assert_eq!(document.sources.items.len(), 2);
    let mut session = WriterSession::new(document);
    let mut source = session.model().sources.items[0].clone();
    source.set(SourceField::Year, "2025");
    session
        .commit(
            session
                .model()
                .edit_sources(&SourceEdit::Put(Box::new(source)))
                .unwrap(),
        )
        .unwrap();
    let bytes = file.write(session.model()).unwrap();
    let (file, document) = DocxFile::open(bytes, Limits::default()).unwrap();
    assert_eq!(document.notes.len(), 2);
    for note in &document.notes {
        assert!(note.citation.is_some() && note.text.contains("2025") && note.text.contains("17"));
    }
    let text = |d: &Document| {
        d.paragraphs()
            .iter()
            .map(|p| p.content.text())
            .collect::<String>()
    };
    assert_eq!(text(&document).matches("Исследование").count(), 1);
    assert!(!text(&document).contains("Не цитировали"));
    let mut session = WriterSession::new(document);
    for note in session.model().notes.clone() {
        let edit = session.model().remove_note(note.kind, &note.id).unwrap();
        session.commit(edit).unwrap();
    }
    assert!(!text(session.model()).contains("Исследование"));
    session
        .commit(
            session
                .model()
                .edit_sources(&SourceEdit::CitedOnly(false))
                .unwrap(),
        )
        .unwrap();
    assert!(text(session.model()).contains("Не цитировали"));
    file.write(session.model()).unwrap();
}

#[test]
fn protected_textbox_and_locked_field_keep_their_sources() {
    let (file, mut session) = open(
        r#"<w:p><w:r><w:pict><w:txbxContent><w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText>CITA</w:instrText></w:r><w:r><w:instrText>TION book</w:instrText></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p></w:txbxContent></w:pict></w:r><w:fldSimple w:fldLock="true" w:instr=" CITATION other "><w:r><w:t>keep</w:t></w:r></w:fldSimple></w:p>"#,
    );
    for tag in ["book", "other"] {
        let mut source = Source {
            tag: tag.into(),
            ..Source::default()
        };
        source.set(SourceField::Title, tag);
        let edit = session
            .model()
            .edit_sources(&SourceEdit::Put(Box::new(source)))
            .unwrap();
        session.commit(edit).unwrap();
        assert!(
            session
                .model()
                .edit_sources(&SourceEdit::Remove(tag.into()))
                .is_err()
        );
    }
    assert_eq!(
        session.model().citation_warnings(Language::English).len(),
        2
    );
    let (xml, _) = save(&file, &session);
    assert!(xml.contains(">keep</w:t>"));
}

#[test]
fn a_year_change_preserves_surrounding_footnote_runs() {
    let (file, mut session) = open("<w:p/>");
    let mut source = Source {
        tag: "book".into(),
        ..Source::default()
    };
    source.set(SourceField::Title, "Title");
    source.set(SourceField::Year, "2020");
    let edit = session
        .model()
        .edit_sources(&SourceEdit::Put(Box::new(source.clone())))
        .unwrap();
    session.commit(edit).unwrap();
    let at = Selection::caret(Position::new(session.model().paragraphs()[0].id, 0));
    let edit = session
        .model()
        .insert_citation_note(&at, ro_writer::NoteKind::Footnote, "book", "")
        .unwrap();
    session.commit(edit).unwrap();
    let mut package =
        Package::open(file.write(session.model()).unwrap(), Limits::default()).unwrap();
    let name = "word/footnotes.xml";
    let xml = String::from_utf8(package.part(name).unwrap().to_vec())
        .unwrap()
        .replace("<w:fldSimple ", "<w:r><w:t>Before</w:t></w:r><w:fldSimple ")
        .replace(
            "</w:fldSimple>",
            "</w:fldSimple><w:r><w:t>After</w:t></w:r>",
        );
    package.replace(name, xml.into_bytes()).unwrap();
    let (file, document) = DocxFile::open(package.to_bytes().unwrap(), Limits::default()).unwrap();
    assert!(
        document
            .edit_sources(&SourceEdit::Remove("book".into()))
            .is_err()
    );
    let mut session = WriterSession::new(document);
    source.set(SourceField::Year, "2026");
    let edit = session
        .model()
        .edit_sources(&SourceEdit::Put(Box::new(source)))
        .unwrap();
    session.commit(edit).unwrap();
    let (_, copy) = save(&file, &session);
    let text = &copy.notes[0].text;
    assert!(text.starts_with("Before ") && text.contains("2026") && text.ends_with("After"));
}
