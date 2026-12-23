//! Правка формул Word.

use ro_codecs::Limits;
use ro_docx::DocxFile;
use ro_i18n::Language;
use ro_opc::Package;
use ro_writer::{Document, EditError, ParagraphId, Position, Selection, WriterSession};

const MAIN: &str = "word/document.xml";

/// Так свойства символов пишет Word.
const FONT: &str = "<w:rPr><w:rFonts w:ascii=\"Cambria Math\" w:hAnsi=\"Cambria Math\"/></w:rPr>";
const CONTROL: &str = "<m:ctrlPr><w:rPr><w:rFonts w:ascii=\"Cambria Math\" w:hAnsi=\"Cambria Math\"/><w:i/></w:rPr></m:ctrlPr>";

fn package(body: &str) -> Vec<u8> {
    let (file, document) = DocxFile::blank(Language::Russian).unwrap();
    let blank = file.write(&document).unwrap();
    let mut package = Package::open(blank, Limits::default()).unwrap();
    let document = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:document \
         xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" \
         xmlns:m=\"http://schemas.openxmlformats.org/officeDocument/2006/math\" \
         xmlns:x=\"urn:rustoffice:unknown\"><w:body><w:p x:note=\"1\"><w:r><w:t>До</w:t></w:r>{body}<w:r><w:t>после</w:t></w:r><x:mark/></w:p></w:body></w:document>"
    );
    package.replace(MAIN, document.into_bytes()).unwrap();
    package.to_bytes().unwrap()
}

fn xml(bytes: &[u8]) -> String {
    let package = Package::open(bytes.to_vec(), Limits::default()).unwrap();
    String::from_utf8(package.part(MAIN).unwrap().to_vec()).unwrap()
}

fn open(math: &str) -> (DocxFile, WriterSession, Vec<u8>) {
    let bytes = package(&format!("<m:oMath>{math}</m:oMath>"));
    let (file, document) = DocxFile::open(bytes.clone(), Limits::default()).unwrap();
    (file, WriterSession::new(document), bytes)
}

fn label(document: &Document) -> String {
    let (_, object) = document.equations(ParagraphId(0)).next().unwrap();
    object.label.clone()
}

fn edit(session: &mut WriterSession, text: &str) -> Result<(), EditError> {
    let (place, _) = session.model().equations(ParagraphId(0)).next().unwrap();
    let edit = session.model().set_equation(place, text)?;
    session.commit(edit)
}

/// Каждая формула записывается, читается той же и больше ничего не меняет.
#[test]
fn every_construct_survives_the_file() {
    let source = "<m:r><m:t>x</m:t></m:r>";
    for text in [
        r"\frac{a_1}{b+c}",
        r"x=\frac{-b±\sqrt{b^2-4ac}}{2a}",
        r"\sum_{i=1}^n{a_i}+\prod{b}",
        r"\sum\nolimits_i{a}+\int\limits_Ω{f}+\int_0^1{x^2}dx",
        r"\begin{pmatrix}a & b \\ c & d\end{pmatrix}",
        r"\begin{cases}x+y&=1 \\ x-y&=3\end{cases}",
        r"\begin{aligned}a&=b+c \\ &=d\end{aligned}",
        r"\left(\frac{a}{b}\right)^2+\left\{x\middle|x>0\right\}",
        r"\left.f\right|_{x=0}",
        r"\sin{x}+\cos^2{y}+\log_2{z}+\lg_3^4{t}",
        r"\lim_{x→0}{f}+\max{g}+\max^2{g}+\min_x^2{h}",
        r"\operatorname{rank}{A}",
        r"\vec{a}+\hat{b}+\overline{cd}+\underline{e}",
        r"\sqrt[3]{x}+\sqrt[]{y}",
        r"{}_2^4\mathrm{He}+\mathbf{F}+\boldsymbol{v}",
        r"S=\text{ площадь круга }\ x<y\&z",
    ] {
        let (file, mut session, bytes) = open(source);
        edit(&mut session, text).unwrap_or_else(|error| panic!("{text}: {error}"));
        let saved = file.write(session.model()).unwrap();
        let (_, again) = DocxFile::open(saved.clone(), Limits::default()).unwrap();
        assert_eq!(label(&again), text);
        let (_, known) = again.equations(ParagraphId(0)).next().unwrap();
        assert!(known.equation.is_some(), "{text}");
        let (before, after) = (xml(&bytes), xml(&saved));
        let around = |xml: &str| {
            let (start, rest) = xml.split_once("<m:oMath>").unwrap();
            let (_, end) = rest.split_once("</m:oMath>").unwrap();
            (start.to_owned(), end.to_owned())
        };
        assert_eq!(around(&before), around(&after), "{text}");
        session.undo();
        assert_eq!(file.write(session.model()).unwrap(), bytes);
    }
}

#[test]
fn font_of_the_equation_is_kept() {
    let math = format!(
        "<m:f><m:fPr>{CONTROL}</m:fPr><m:num><m:r>{FONT}<m:t>a</m:t></m:r></m:num>\
         <m:den><m:r>{FONT}<m:t>b</m:t></m:r></m:den></m:f>"
    );
    let (file, mut session, bytes) = open(&math);
    assert_eq!(label(session.model()), r"\frac{a}{b}");
    edit(&mut session, r"\frac{a}{\sqrt{c}}").unwrap();
    let after = xml(&file.write(session.model()).unwrap());
    let expected = format!(
        "<m:den><m:rad><m:radPr><m:degHide m:val=\"1\"/>{CONTROL}</m:radPr><m:deg/><m:e><m:r>{FONT}<m:t>c</m:t></m:r></m:e></m:rad></m:den>"
    );
    let before = format!("<m:den><m:r>{FONT}<m:t>b</m:t></m:r></m:den>");
    assert_eq!(after, xml(&bytes).replace(&before, &expected));
}

#[test]
fn separate_equation_keeps_its_alignment() {
    let body = "<m:oMathPara><m:oMathParaPr><m:jc m:val=\"left\"/></m:oMathParaPr><m:oMath><m:r><m:t>x</m:t></m:r></m:oMath></m:oMathPara>";
    let bytes = package(body);
    let (file, document) = DocxFile::open(bytes.clone(), Limits::default()).unwrap();
    let alignment = |document: &ro_writer::Document| {
        let paragraphs = document.paragraphs().iter();
        let mut objects = paragraphs.flat_map(|paragraph| paragraph.content.objects());
        objects.next().unwrap().block
    };
    assert_eq!(alignment(&document), Some(ro_writer::Alignment::Start));
    let mut session = WriterSession::new(document);
    edit(&mut session, "y").unwrap();
    assert_eq!(
        alignment(session.model()),
        Some(ro_writer::Alignment::Start)
    );
    let after = xml(&file.write(session.model()).unwrap());
    assert_eq!(after, xml(&bytes).replace(">x<", ">y<"));
    // У формулы внутри текста своего выравнивания нет.
    let inline = package("<m:oMath><m:r><m:t>x</m:t></m:r></m:oMath>");
    let (_, document) = DocxFile::open(inline, Limits::default()).unwrap();
    assert_eq!(alignment(&document), None);
}

/// Формула, часть которой запись не выразит, остаётся нетронутой.
#[test]
fn incomplete_notation_protects_the_equation() {
    let run = "<m:r><m:t>x</m:t></m:r>";
    let red = "<m:r><w:rPr><w:color w:val=\"FF0000\"/></w:rPr><m:t>y</m:t></m:r>";
    for math in [
        // Один символ другого цвета.
        format!("{run}{red}"),
        // Обведённая формула.
        format!("<m:borderBox><m:e>{run}</m:e></m:borderBox>"),
        // Дробь без черты и незнакомое свойство.
        format!(
            "<m:f><m:fPr><m:type m:val=\"noBar\"/></m:fPr><m:num>{run}</m:num><m:den>{run}</m:den></m:f>"
        ),
        format!(
            "<m:f><m:fPr><m:new m:val=\"1\"/></m:fPr><m:num>{run}</m:num><m:den>{run}</m:den></m:f>"
        ),
        // Закладка, исправление и чужой элемент внутри.
        format!("{run}<w:bookmarkStart w:id=\"1\" w:name=\"a\"/>"),
        format!("<w:ins w:id=\"1\" w:author=\"Анна\">{run}</w:ins>"),
        format!("{run}<x:mark/>"),
        // Рукописный шрифт и перенос строки.
        "<m:r><m:rPr><m:scr m:val=\"script\"/></m:rPr><m:t>x</m:t></m:r>".to_owned(),
        "<m:r><m:t>x</m:t><w:br/></m:r>".to_owned(),
        // Столбцы матрицы прижаты к краю.
        format!(
            "<m:m><m:mPr><m:mcs><m:mc><m:mcPr><m:count m:val=\"1\"/><m:mcJc m:val=\"left\"/></m:mcPr></m:mc></m:mcs></m:mPr><m:mr><m:e>{run}</m:e></m:mr></m:m>"
        ),
        // Чужой атрибут.
        "<m:r x:id=\"1\"><m:t>x</m:t></m:r>".to_owned(),
        String::new(),
    ] {
        let (file, mut session, bytes) = open(&math);
        assert_eq!(
            edit(&mut session, "z"),
            Err(EditError::ProtectedEquation),
            "{math}"
        );
        // Текст рядом меняется, формула остаётся прежней.
        let found = session.model().find("после").remove(0);
        let selection = Selection::within(found.paragraph, found.range);
        let edit = session.model().insert_text(&selection, "затем").unwrap();
        session.commit(edit).unwrap();
        let after = xml(&file.write(session.model()).unwrap());
        assert_eq!(after, xml(&bytes).replace("после", "затем"), "{math}");
    }
}

#[test]
fn equation_and_text_change_together() {
    let (file, mut session, bytes) = open("<m:r><m:t>x</m:t></m:r>");
    edit(&mut session, "x^2").unwrap();
    let found = session.model().find("До").remove(0);
    let selection = Selection::within(found.paragraph, found.range);
    let replace = session.model().insert_text(&selection, "Сначала ").unwrap();
    session.commit(replace).unwrap();
    let after = xml(&file.write(session.model()).unwrap());
    let expected = xml(&bytes)
        .replace("<w:t>До</w:t>", "<w:t xml:space=\"preserve\">Сначала </w:t>")
        .replace(
            "<m:r><m:t>x</m:t></m:r>",
            "<m:sSup><m:e><m:r><m:t>x</m:t></m:r></m:e><m:sup><m:r><m:t>2</m:t></m:r></m:sup></m:sSup>",
        );
    assert_eq!(after, expected);
}

fn insert(session: &mut WriterSession, paragraph: u32, offset: usize, text: &str) {
    let place = Selection::caret(Position::new(ParagraphId(paragraph), offset));
    let edit = session.model().insert_equation(&place, text).unwrap();
    session.commit(edit).unwrap();
}

fn labels(document: &Document) -> Vec<(String, Option<ro_writer::Alignment>)> {
    let paragraphs = document.paragraphs().iter();
    paragraphs
        .flat_map(|paragraph| paragraph.content.objects())
        .map(|object| (object.label.clone(), object.block))
        .collect()
}

/// Новая формула встаёт в середину участка, соседний текст не меняется.
#[test]
fn new_equation_is_written_inside_the_text() {
    let (file, mut session, _) = open("<m:r><m:t>x</m:t></m:r>");
    insert(&mut session, 0, "д".len(), r"\frac{a}{b}");
    let bytes = file.write(session.model()).unwrap();
    let (_, document) = DocxFile::open(bytes, Limits::default()).unwrap();
    assert_eq!(
        labels(&document),
        [(r"\frac{a}{b}".to_owned(), None), ("x".to_owned(), None)]
    );
    assert_eq!(
        document.paragraphs()[0].current_text(),
        session.model().paragraphs()[0].current_text()
    );
}

/// В пустом абзаце формула стоит отдельной строкой, рядом с текстом — в нём.
#[test]
fn new_equation_takes_its_own_line_only_when_alone() {
    let (file, document) = DocxFile::blank(Language::Russian).unwrap();
    let first = document.paragraphs()[0].id;
    let mut session = WriterSession::new(document);
    insert(&mut session, first.0, 0, "E=mc^2");
    let read = |session: &WriterSession| {
        let bytes = file.write(session.model()).unwrap();
        labels(&DocxFile::open(bytes, Limits::default()).unwrap().1)
    };
    let center = Some(ro_writer::Alignment::Center);
    assert_eq!(read(&session), [("E=mc^2".to_owned(), center)]);
    let start = Selection::caret(Position::new(first, 0));
    let edit = session.model().insert_text(&start, "Энергия ").unwrap();
    session.commit(edit).unwrap();
    assert_eq!(read(&session), [("E=mc^2".to_owned(), None)]);
}

/// Формула с оформлением переезжает в новый абзац целиком и удаляется.
#[test]
fn known_equation_moves_with_its_look_and_can_be_deleted() {
    let math = format!("<m:r>{FONT}<m:t>b</m:t></m:r>");
    let (file, mut session, _) = open(&math);
    let text = session.model().paragraphs()[0].text().to_owned();
    let at = text.find(ro_writer::OBJECT).unwrap();
    let place = |offset| Position::new(ParagraphId(0), offset);
    let edit = session
        .model()
        .insert_text(&Selection::caret(place(at)), "\n");
    session.commit(edit.unwrap()).unwrap();
    let after = xml(&file.write(session.model()).unwrap());
    assert_eq!(
        after.matches(&format!("<m:oMath>{math}</m:oMath>")).count(),
        1
    );
    session.undo();
    let whole = Selection {
        anchor: place(at),
        head: place(at + ro_writer::OBJECT.len_utf8()),
    };
    let edit = session.model().delete_selection(&whole).unwrap();
    session.commit(edit).unwrap();
    let after = xml(&file.write(session.model()).unwrap());
    assert!(!after.contains("<m:oMath>"));
}
