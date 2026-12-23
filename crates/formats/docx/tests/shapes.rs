//! Фигуры, надписи и схемы: чтение, правка вида и текста, свободное место.

use ro_codecs::Limits;
use ro_docx::DocxFile;
use ro_opc::Package;
use ro_writer::figures::{Diagram, DiagramKind, Figure, FigureChange};
use ro_writer::{
    Document, Float, ImageWrap, InlineObject, LayoutEdit, Position, Selection, Shift, WriterSession,
};

const W01: &[u8] = include_bytes!("../../../../fixtures/synthetic/W01.docx");
const SHAPE: &str = r#"<w:p><w:r><w:t>До</w:t></w:r><w:r>
<mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006">
<mc:Choice Requires="wps" xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape">
<w:drawing><wp:anchor xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" distT="0" distB="0" distL="0" distR="0" simplePos="0" relativeHeight="7" behindDoc="1" locked="0" layoutInCell="1" allowOverlap="1">
<wp:simplePos x="0" y="0"/><wp:positionH relativeFrom="page"><wp:posOffset>127000</wp:posOffset></wp:positionH>
<wp:positionV relativeFrom="paragraph"><wp:posOffset>254000</wp:posOffset></wp:positionV>
<wp:extent cx="1270000" cy="635000"/><wp:effectExtent l="0" t="0" r="0" b="0"/><wp:wrapNone/>
<wp:docPr id="41" name="Надпись 1"/><wp:cNvGraphicFramePr/>
<a:graphic xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape">
<wps:wsp><wps:cNvSpPr txBox="1"/><wps:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="1270000" cy="635000"/></a:xfrm>
<a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="FFF4CC"/></a:solidFill></wps:spPr>
<wps:txbx><w:txbxContent><w:p><w:r><w:t>Внутри</w:t></w:r></w:p></w:txbxContent></wps:txbx><wps:bodyPr/></wps:wsp>
</a:graphicData></a:graphic></wp:anchor></w:drawing></mc:Choice>
<mc:Fallback><w:t>старая копия</w:t></mc:Fallback></mc:AlternateContent></w:r></w:p>"#;

fn xml(bytes: &[u8]) -> String {
    let package = Package::open(bytes.to_vec(), Limits::default()).unwrap();
    String::from_utf8(package.part("word/document.xml").unwrap().to_vec()).unwrap()
}

fn sample() -> Vec<u8> {
    let mut package = Package::open(W01.to_vec(), Limits::default()).unwrap();
    let source = xml(W01);
    let start = source.find("<w:body>").unwrap() + "<w:body>".len();
    let end = source.rfind("<w:sectPr>").unwrap();
    let source = source[..start].to_owned() + SHAPE + &source[end..];
    let part = source.into_bytes();
    package.replace("word/document.xml", part).unwrap();
    package.to_bytes().unwrap()
}

fn open(bytes: Vec<u8>) -> (DocxFile, WriterSession) {
    let (file, document) = DocxFile::open(bytes, Limits::default()).unwrap();
    (file, WriterSession::new(document))
}

fn first(document: &Document) -> (Selection, &InlineObject) {
    let id = document.paragraphs()[0].id;
    document.shapes(id)[0]
}

fn text(document: &Document) -> String {
    first(document).1.shape.as_ref().unwrap().art.text()
}

#[test]
fn anchored_text_box_is_read_changed_and_written() {
    let (file, mut session) = open(sample());
    let (place, object) = first(session.model());
    assert_eq!(object.size, Some((100.0, 50.0)));
    assert!(matches!(object.image_wrap, Some(ImageWrap::Free(own)) if own.is_behind));
    assert_eq!(text(session.model()), "Внутри");
    let change = FigureChange {
        text: Some("Новое".to_owned()),
        ..FigureChange::default()
    };
    let edit = session.model().change_figure(&place, &change).unwrap();
    session.commit(edit).unwrap();
    let saved = file.write(session.model()).unwrap();
    // Запасная запись показывала бы старым программам прежний текст.
    assert!(!xml(&saved).contains("старая копия"));
    let (_, again) = open(saved);
    assert_eq!(text(again.model()), "Новое");
    let wrap = |session: &WriterSession| first(session.model()).1.image_wrap;
    assert_eq!(wrap(&again), wrap(&session));
}

#[test]
fn untouched_shape_keeps_its_source() {
    let (file, mut session) = open(sample());
    let id = session.model().paragraphs()[0].id;
    let edit = session
        .model()
        .insert_text(&Selection::within(id, 0..0), "Вот ")
        .unwrap();
    session.commit(edit).unwrap();
    let saved = xml(&file.write(session.model()).unwrap());
    assert!(saved.contains("старая копия"));
}

#[test]
fn new_shape_is_moved_in_front_of_text() {
    let (file, mut session) = open(W01.to_vec());
    let id = session.model().paragraphs()[0].id;
    let figure = Figure::text_box(1100);
    let edit = session
        .model()
        .insert_figure(Position::new(id, 0), figure, "Надпись")
        .unwrap();
    session.commit(edit).unwrap();
    let (place, _) = first(session.model());
    let across = (Default::default(), Shift::At(635_000));
    let float = Float {
        across,
        ..Float::default()
    };
    let edit = LayoutEdit::WrapImage(ImageWrap::Free(float));
    let edit = session.model().layout_edit(&place, &edit).unwrap();
    session.commit(edit).unwrap();
    let (_, again) = open(file.write(session.model()).unwrap());
    let wrap = first(again.model()).1.image_wrap;
    assert!(matches!(wrap, Some(ImageWrap::Free(own)) if own.across == across && !own.is_behind));
}

#[test]
fn diagram_is_written_resized_and_changed_again() {
    let (file, mut session) = open(W01.to_vec());
    let id = session.model().paragraphs()[0].id;
    let at = Position::new(id, 0);
    let own = Diagram::new(DiagramKind::Process);
    let edit = session.model().insert_figure(at, own, "Схема").unwrap();
    session.commit(edit).unwrap();
    let change = |session: &mut WriterSession, text: &str| {
        let (place, _) = first(session.model());
        let change = FigureChange {
            text: Some(text.to_owned()),
            ..FigureChange::default()
        };
        let edit = session.model().change_figure(&place, &change).unwrap();
        session.commit(edit).unwrap();
    };
    change(&mut session, "План\n\tСрок\nГотово");
    let (file, mut again) = open(file.write(session.model()).unwrap());
    let kind = |session: &WriterSession| {
        let shape = first(session.model()).1.shape.as_ref().unwrap();
        shape.art.diagram().and_then(Diagram::kind)
    };
    assert_eq!(text(again.model()), "План\n\tСрок\nГотово");
    assert_eq!(kind(&again), Some(DiagramKind::Process));
    let (place, _) = first(again.model());
    let edit = again
        .model()
        .layout_edit(&place, &LayoutEdit::ImageHeight(2400));
    let edit = edit.unwrap();
    again.commit(edit).unwrap();
    change(&mut again, "План\nГотово");
    let bytes = file.write(again.model()).unwrap();
    let package = Package::open(bytes.clone(), Limits::default()).unwrap();
    let parts = package
        .part_names()
        .filter(|name| name.contains("/diagrams/"));
    // Прежние части в файле не остались.
    assert_eq!(parts.count(), 5);
    let (file, mut last) = open(bytes);
    assert_eq!(text(last.model()), "План\nГотово");
    assert_eq!(kind(&last), Some(DiagramKind::Process));
    // Вместе со схемой из файла уходят и её части: в них остался бы текст.
    let (place, _) = first(last.model());
    let edit = last.model().delete_selection(&place).unwrap();
    last.commit(edit).unwrap();
    let package = file.write(last.model()).unwrap();
    let package = Package::open(package, Limits::default()).unwrap();
    assert!(!package.part_names().any(|name| name.contains("/diagrams/")));
}
