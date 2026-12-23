//! Элементы управления: чтение, заполнение, новые и снятые.

use ro_codecs::Limits;
use ro_docx::DocxFile;
use ro_i18n::Language;
use ro_opc::Package;
use ro_writer::{
    CheckBox, Control, ControlKind, ControlValue, ParagraphId, Position, Selection, WriterSession,
};

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const FORM: &str = r#"<w:p><w:r><w:t xml:space="preserve">Имя: </w:t></w:r><w:sdt><w:sdtPr><w:alias w:val="Имя"/><w:tag w:val="name"/><w:id w:val="77"/><w:placeholder><w:docPart w:val="X"/></w:placeholder><w:showingPlcHdr/><w:text/></w:sdtPr><w:sdtContent><w:r><w:rPr><w:color w:val="808080"/></w:rPr><w:t>Введите имя</w:t></w:r></w:sdtContent></w:sdt></w:p><w:sdt><w:sdtPr><w:tag w:val="size"/><w:dropDownList><w:listItem w:displayText="Малый" w:value="S"/><w:listItem w:displayText="Большой" w:value="L"/></w:dropDownList></w:sdtPr><w:sdtContent><w:p><w:r><w:t>Малый</w:t></w:r></w:p></w:sdtContent></w:sdt>"#;

fn open(body: &str) -> (DocxFile, WriterSession) {
    let (blank, document) = DocxFile::blank(Language::Russian).unwrap();
    let blank = blank.write(&document).unwrap();
    let mut package = Package::open(blank, Limits::default()).unwrap();
    let xml =
        format!("<w:document xmlns:w=\"{W}\"><w:body>{body}<w:sectPr/></w:body></w:document>");
    package
        .replace("word/document.xml", xml.into_bytes())
        .unwrap();
    let bytes = package.to_bytes().unwrap();
    let (file, document) = DocxFile::open(bytes, Limits::default()).unwrap();
    (file, WriterSession::new(document))
}

fn saved(file: &DocxFile, session: &WriterSession) -> String {
    let bytes = file.write(session.model()).unwrap();
    let package = Package::open(bytes, Limits::default()).unwrap();
    String::from_utf8(package.part("word/document.xml").unwrap().to_vec()).unwrap()
}

#[test]
fn a_filled_form_keeps_other_settings() {
    let (file, mut session) = open(FORM);
    let known = session.model().controls();
    assert_eq!((known.len(), known[0].is_empty()), (2, true));
    for (at, value) in [(0, "Ира"), (1, "l")] {
        let id = known[at].control.id;
        let edit = session
            .model()
            .fill_control(id, &ControlValue::Text(value.into()));
        session.commit(edit.unwrap()).unwrap();
    }
    let xml = saved(&file, &session);
    assert!(xml.contains("<w:t>Ира</w:t>") && xml.contains("<w:t>Большой</w:t>"));
    assert!(xml.contains("w:docPart w:val=\"X\"") && !xml.contains("showingPlcHdr"));
}

#[test]
fn new_and_removed_controls_are_written() {
    let (file, mut session) = open(FORM);
    let id = session.model().controls()[1].control.id;
    let edit = session.model().remove_control(id).unwrap();
    session.commit(edit).unwrap();
    let start = Selection::caret(Position::new(ParagraphId(0), 0));
    let control = Control {
        kind: ControlKind::Check(CheckBox::default()),
        title: "Согласие".into(),
        ..Control::default()
    };
    let edit = session.model().insert_control(&start, &control).unwrap();
    session.commit(edit).unwrap();
    let xml = saved(&file, &session);
    assert!(xml.contains("w14:checkbox") && !xml.contains("dropDownList"));
    assert!(xml.contains("<w:t>Малый</w:t>"));
}

/// Добавляет абзац после первого и возвращает записанный документ.
fn with_a_new_paragraph(body: &str) -> String {
    let (file, mut session) = open(body);
    let first = &session.model().paragraphs()[0];
    let end = Selection::caret(Position::new(first.id, first.len()));
    let edit = session.model().insert_text(&end, "\nНовый").unwrap();
    session.commit(edit).unwrap();
    saved(&file, &session)
}

#[test]
fn a_new_paragraph_does_not_repeat_nested_controls() {
    let body = r#"<w:p><w:sdt><w:sdtPr><w:alias w:val="Снаружи"/><w:id w:val="1"/></w:sdtPr><w:sdtContent><w:sdt><w:sdtPr><w:alias w:val="Внутри"/><w:id w:val="2"/></w:sdtPr><w:sdtContent><w:r><w:t>Тема</w:t></w:r></w:sdtContent></w:sdt></w:sdtContent></w:sdt></w:p>"#;
    let xml = with_a_new_paragraph(body);
    assert!(xml.contains("Новый"));
    for name in ["Снаружи", "Внутри"] {
        assert_eq!(xml.matches(name).count(), 1, "{xml}");
    }
}

#[test]
fn a_new_paragraph_leaves_the_text_box_of_its_neighbour() {
    let body = r#"<w:p><w:r><w:pict><w:txbxContent><w:p><w:proofErr w:type="spellStart"/><w:r><w:t>В рамке</w:t></w:r></w:p></w:txbxContent></w:pict></w:r></w:p>"#;
    let xml = with_a_new_paragraph(body);
    assert!(xml.contains("Новый"));
    assert_eq!(xml.matches("В рамке").count(), 1, "{xml}");
}

#[test]
fn the_first_paragraph_goes_into_an_empty_body() {
    let xml = with_a_new_paragraph("");
    let place = xml.find("Новый").unwrap();
    assert!(xml.find("<w:body>").unwrap() < place && place < xml.find("<w:sectPr").unwrap());
}
