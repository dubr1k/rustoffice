//! Макросы меняют документ через объектные модели, а отменяются одним шагом.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use ro_automation::{Desk, Errand, InputBox, MessageBox, Stopped};
use ro_documents::{DocumentKind, OpenDocument, OpenOptions};
use ro_i18n::Language;
use ro_macros::{Module, Project};

#[derive(Default)]
struct Notes(Vec<String>);

impl Desk for Notes {
    fn message(&mut self, message: &MessageBox) -> i32 {
        self.0.push(message.text.clone());
        6
    }

    fn input(&mut self, _: &InputBox) -> Option<String> {
        None
    }

    fn print(&mut self, line: &str) {
        self.0.push(line.to_owned());
    }

    fn now(&mut self) -> f64 {
        46_000.5
    }
}

fn document(kind: DocumentKind) -> OpenDocument {
    OpenDocument::blank(kind, &OpenOptions::default()).unwrap()
}

/// Выполняет `Main` и применяет правку. Возвращает напечатанное.
fn run(document: &mut OpenDocument, body: &str) -> Result<Vec<String>, Stopped> {
    let project = Some(Arc::new(Project {
        modules: vec![Module {
            name: "Module1".into(),
            code: format!("Sub Main()\n{body}\nEnd Sub\n"),
            ..Module::default()
        }],
        ..Project::default()
    }));
    match document {
        OpenDocument::Writer(own) => own.session.brief(|model| model.macros = project),
        OpenDocument::Sheets(own) => own.session.brief(|model| model.macros = project),
        OpenDocument::Slides(own) => own.session.brief(|model| model.macros = project),
        _ => unreachable!("в этом документе макросов не бывает"),
    }
    let place = ("Module1", "Main");
    let errand = Errand::new(document, "Test".into(), place, Language::English).unwrap();
    let mut notes = Notes::default();
    let plan = errand
        .run(&mut notes, Arc::new(AtomicBool::new(false)))?
        .plan;
    if let Some(plan) = plan {
        plan.apply(document).unwrap();
    }
    Ok(notes.0)
}

#[test]
fn excel_fills_cells_and_undoes_them_at_once() {
    let mut book = document(DocumentKind::Sheets);
    let body = r#"
Dim i As Long
For i = 1 To 3
    Cells(i, 1).Value = i * 10
Next
Range("A4").Formula = "=SUM(A1:A3)"
Range("A4").Font.Bold = True
Debug.Print Range("A4").Value"#;
    assert_eq!(run(&mut book, body).unwrap(), [" 60 "]);
    let check = r#"Debug.Print Range("A4").Formula, Range("A4").Font.Bold"#;
    assert!(run(&mut book, check).unwrap()[0].starts_with("=SUM(A1:A3)"));
    assert!(book.undo());
    let empty = r#"Debug.Print IsEmpty(Range("A1").Value), IsEmpty(Range("A4").Value)"#;
    assert!(!run(&mut book, empty).unwrap()[0].contains("False"));
}

#[test]
fn word_writes_and_replaces_text() {
    let mut text = document(DocumentKind::Writer);
    let body = r#"
ActiveDocument.Content.Text = "Red apple"
ActiveDocument.Paragraphs(1).Range.Font.Bold = True
With ActiveDocument.Content.Find
    .Text = "apple"
    .Replacement.Text = "pear"
    .Execute Replace:=wdReplaceAll
End With"#;
    run(&mut text, body).unwrap();
    let check = "Debug.Print ActiveDocument.Paragraphs(1).Range.Text";
    assert!(run(&mut text, check).unwrap()[0].starts_with("Red pear"));
    assert!(text.undo());
    assert!(!run(&mut text, check).unwrap()[0].contains("Red"));
}

#[test]
fn power_point_adds_a_slide_with_a_shape() {
    let mut deck = document(DocumentKind::Slides);
    let body = r#"
Dim s As Object
Set s = ActivePresentation.Slides.Add(1, ppLayoutBlank)
With s.Shapes.AddShape(msoShapeRectangle, 10, 20, 100, 50)
    .Name = "Box"
    .TextFrame.TextRange.Text = "Hello"
End With"#;
    run(&mut deck, body).unwrap();
    let check = r#"
With ActivePresentation.Slides(1).Shapes("Box")
    Debug.Print .TextFrame.TextRange.Text
    Debug.Print .Width
End With"#;
    assert_eq!(run(&mut deck, check).unwrap(), ["Hello", " 100 "]);
    assert!(deck.undo());
}

#[test]
fn failure_leaves_the_document_alone() {
    let mut book = document(DocumentKind::Sheets);
    let revision = book.revision();
    let body = "Range(\"A1\").Value = 1\nOn Error Resume Next\nShell \"calc\"";
    let stopped = run(&mut book, body).unwrap_err();
    assert!(matches!(stopped, Stopped::Failure(_)));
    assert_eq!(book.revision(), revision);
    assert!(book.undo_label().is_none());
}
