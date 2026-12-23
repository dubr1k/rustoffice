//! Записанный макрос повторяет действия на пустом документе.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use ro_automation::{Desk, Errand, InputBox, MessageBox, Recorded, Recorder};
use ro_calc::Cell;
use ro_commands::{Edit, edit_macros};
use ro_documents::{DocumentKind, OpenDocument, OpenOptions};
use ro_i18n::Language;
use ro_sheets::Selection;

struct Silent;

impl Desk for Silent {
    fn message(&mut self, _: &MessageBox) -> i32 {
        1
    }

    fn input(&mut self, _: &InputBox) -> Option<String> {
        None
    }

    fn print(&mut self, _: &str) {}

    fn now(&mut self) -> f64 {
        46_000.5
    }
}

fn blank(kind: DocumentKind) -> OpenDocument {
    OpenDocument::blank(kind, &OpenOptions::default()).unwrap()
}

fn code(own: &Recorded) -> &str {
    match &own.edit {
        Edit::SetMacro { code, .. } => code,
        other => panic!("неожиданная правка {other:?}"),
    }
}

/// Записывает работу и повторяет её на пустом документе того же вида.
fn repeat(kind: DocumentKind, work: impl FnOnce(&mut OpenDocument)) -> (OpenDocument, Recorded) {
    let mut source = blank(kind);
    let recorder = Recorder::start(&mut source).unwrap();
    work(&mut source);
    let recording = recorder.finish(&source).unwrap();
    let own = recording.write().unwrap().placed(None, Language::Russian);

    let mut copy = blank(kind);
    edit_macros(&mut copy, &own.edit, None).unwrap();
    let place = (own.module.as_str(), own.procedure.as_str());
    let errand = Errand::new(&copy, "Test".into(), place, Language::Russian).unwrap();
    let plan = errand.run(&mut Silent, Arc::new(AtomicBool::new(false)));
    let plan = plan.unwrap_or_else(|error| panic!("{error}\n{}", code(&own)));
    plan.plan.unwrap().apply(&mut copy).unwrap();
    (copy, own)
}

#[test]
fn work_in_a_book_is_repeated() {
    let (copy, own) = repeat(DocumentKind::Sheets, |book| {
        let OpenDocument::Sheets(book) = book else {
            unreachable!()
        };
        let session = &mut book.session;
        let sheet = session.model().first_sheet().unwrap();
        let key = |row, column| ro_calc::CellKey::new(sheet, Cell::new(row, column));
        for (row, text) in ["3", "1", "текст", "'007"].into_iter().enumerate() {
            let step = session
                .model()
                .enter(key(row as u32, 0), text, Language::Russian);
            session.commit(step.unwrap()).unwrap();
        }
        let step = session.model().enter(key(0, 1), "=A1*2", Language::Russian);
        session.commit(step.unwrap()).unwrap();
        let range = Selection {
            sheet,
            active: Cell::new(0, 0),
            anchor: Cell::new(1, 1),
        };
        let step = session.model().restyle(&range, |own| {
            own.bold = true;
            own.fill = Some([255, 0, 0]);
        });
        session.commit(step.unwrap()).unwrap();
    });
    assert_eq!((own.skipped, own.procedure.as_str()), (0, "Macro1"));
    assert!(
        code(&own).contains("With Range(\"A1:B2\")"),
        "{}",
        code(&own)
    );
    let OpenDocument::Sheets(copy) = copy else {
        unreachable!()
    };
    let book = copy.session.model();
    let sheet = book.first_sheet().unwrap();
    let key = |row, column| ro_calc::CellKey::new(sheet, Cell::new(row, column));
    assert_eq!(book.book.value(key(0, 1)), ro_calc::Value::Number(6.0));
    assert_eq!(book.book.value(key(3, 0)), ro_calc::Value::text("007"));
    assert!(book.format(key(1, 1)).bold && !book.format(key(2, 0)).bold);
    assert_eq!(book.format(key(0, 0)).fill, Some([255, 0, 0]));
}

#[test]
fn typing_in_a_text_is_repeated() {
    let (copy, own) = repeat(DocumentKind::Writer, |text| {
        let OpenDocument::Writer(text) = text else {
            unreachable!()
        };
        let session = &mut text.session;
        for typed in ["Первый", "\n", "Второй \"абзац\""] {
            let step = session.model().insert_text(session.selection(), typed);
            session.commit(step.unwrap()).unwrap();
        }
        let first = session.model().paragraphs()[0].id;
        session.select(ro_writer::Selection::within(first, 0.."Перв".len()));
        let change = ro_writer::FormatChange::Bold(true);
        let step = session.model().set_format(session.selection(), change);
        session.commit(step.unwrap()).unwrap();
    });
    assert_eq!(own.skipped, 0, "{}", code(&own));
    let OpenDocument::Writer(copy) = copy else {
        unreachable!()
    };
    let model = copy.session.model();
    let lines: Vec<&str> = model.paragraphs().iter().map(|own| own.text()).collect();
    assert_eq!(lines, ["Первый", "Второй \"абзац\""]);
    let runs = model.paragraphs()[0].content.runs();
    assert_eq!(
        (runs[0].len, runs[0].format.bold),
        ("Перв".len(), Some(true))
    );
}

#[test]
fn work_with_shapes_is_repeated() {
    let frame = ro_slides::Frame::new(127_000, 254_000, 1_270_000, 635_000);
    let (copy, own) = repeat(DocumentKind::Slides, |deck| {
        let OpenDocument::Slides(deck) = deck else {
            unreachable!()
        };
        let session = &mut deck.session;
        let slide = session.model().slides[0].id;
        let shape = ro_slides::Shape::text_box("Подпись", frame, "Привет");
        let step = session.model().add_shape(slide, shape);
        session.commit(step.unwrap()).unwrap();
    });
    assert_eq!(own.skipped, 0, "{}", code(&own));
    let OpenDocument::Slides(copy) = copy else {
        unreachable!()
    };
    let slide = &copy.session.model().slides[0];
    let shape = slide.shapes.iter().find(|own| own.name == "Подпись");
    let shape = shape.unwrap();
    assert_eq!((shape.frame, shape.plain_text()), (frame, "Привет".into()));
}

#[test]
fn undone_work_leaves_nothing_to_record() {
    let mut book = blank(DocumentKind::Sheets);
    let recorder = Recorder::start(&mut book).unwrap();
    assert!(recorder.finish(&book).is_none());
    let mut page = blank(DocumentKind::Markdown);
    assert!(Recorder::start(&mut page).is_none());
}
