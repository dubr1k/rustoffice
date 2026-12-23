//! Код документа отвечает на события: открытие, правки, запись и закрытие.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use ro_automation::{Desk, Errand, Handlers, InputBox, MessageBox, Occasion, Outcome, Watch};
use ro_calc::{Cell, CellKey, Range, Value};
use ro_documents::{DocumentKind, OpenDocument, OpenOptions};
use ro_i18n::{Language, Phrase};
use ro_macros::{Module, ModuleKind, Project};
use ro_sheets::{Content, Operation, SheetsTransaction};

#[derive(Default)]
struct Notes(Vec<String>);

impl Desk for Notes {
    fn message(&mut self, _: &MessageBox) -> i32 {
        1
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

fn module(name: &str, kind: ModuleKind, code: &str) -> Module {
    Module {
        name: name.into(),
        kind,
        code: code.into(),
        ..Module::default()
    }
}

fn book(modules: Vec<Module>) -> OpenDocument {
    let mut document = OpenDocument::blank(DocumentKind::Sheets, &OpenOptions::default()).unwrap();
    let project = Project {
        modules,
        ..Project::default()
    };
    if let OpenDocument::Sheets(own) = &mut document {
        own.session
            .brief(|model| model.macros = Some(Arc::new(project)));
    }
    document
}

fn answer(document: &mut OpenDocument, all: Vec<Occasion>) -> (Vec<String>, bool) {
    let errand = Errand::respond(document, "Test".into(), all, Language::English).unwrap();
    let mut notes = Notes::default();
    let done = errand.run(&mut notes, Arc::new(AtomicBool::new(false)));
    let Outcome { plan, is_refused } = done.unwrap();
    if let Some(plan) = plan {
        plan.apply(document).unwrap();
    }
    (notes.0, is_refused)
}

fn first_sheet(document: &OpenDocument) -> ro_calc::SheetId {
    let OpenDocument::Sheets(own) = document else {
        unreachable!("это книга");
    };
    own.session.selection().sheet
}

fn value(document: &OpenDocument, row: u32, column: u32) -> Value {
    let key = CellKey::new(first_sheet(document), Cell::new(row, column));
    let OpenDocument::Sheets(own) = document else {
        unreachable!("это книга");
    };
    own.session.model().book.value(key).clone()
}

const SHEET: &str = "Private Sub Worksheet_Change(ByVal Target As Range)
    Debug.Print \"sheet \" & Target.Address(False, False)
    If Target.Column > 1 Then Exit Sub
    Target.Offset(0, 1).Value = Target.Value * 2
End Sub
";

#[test]
fn an_edit_reaches_the_sheet_and_then_the_book() {
    let mut document = book(vec![
        module(
            "ThisWorkbook",
            ModuleKind::Document,
            "Private Sub Workbook_SheetChange(ByVal Sh As Object, ByVal Target As Range)
    Debug.Print \"book \" & Target.Address(False, False)
End Sub
",
        ),
        module("Sheet1", ModuleKind::Document, SHEET),
    ]);
    let mut watch = Watch::start(&document).unwrap();
    assert!(watch.notice(&document).is_empty());
    if let OpenDocument::Sheets(own) = &mut document {
        let operation = Operation::SetCell {
            key: CellKey::new(own.session.selection().sheet, Cell::new(0, 0)),
            content: Content::Value(Value::Number(21.0)),
        };
        let label = Phrase::new("Ввод", "Typing");
        let edit = SheetsTransaction::single(label, operation);
        own.session.commit(edit).unwrap();
    }
    let mut seen = watch.notice(&document);
    seen.retain(|own| matches!(own, Occasion::Changed(..)));
    let place = Range::cell(Cell::new(0, 0));
    assert_eq!(
        seen,
        [Occasion::Changed(first_sheet(&document), vec![place])]
    );

    // Правка обработчика сама становится событием.
    let (notes, _) = answer(&mut document, seen);
    assert_eq!(notes, ["sheet A1", "sheet B1", "book B1", "book A1"]);
    assert_eq!(value(&document, 0, 1), Value::Number(42.0));
}

#[test]
fn enable_events_drops_the_answers() {
    let code = "Sub Auto_Open()
    Application.EnableEvents = False
    Range(\"A1\").Value = 1
    Application.EnableEvents = True
    Range(\"A2\").Value = 2
End Sub
";
    let mut document = book(vec![
        module("Sheet1", ModuleKind::Document, SHEET),
        module("Module1", ModuleKind::Procedural, code),
    ]);
    let (notes, _) = answer(&mut document, vec![Occasion::Open]);
    assert_eq!(notes, ["sheet A2", "sheet B2"]);
}

#[test]
fn the_book_can_refuse() {
    let code = "Private Sub Workbook_BeforeClose(Cancel As Boolean)
    Cancel = Range(\"A1\").Value <> 1
End Sub
";
    let close = "Sub Auto_Close()\n    Debug.Print \"closed\"\nEnd Sub\n";
    let mut document = book(vec![
        module("ThisWorkbook", ModuleKind::Document, code),
        module("Module1", ModuleKind::Procedural, close),
    ]);
    let handlers = Handlers::of(&document).unwrap();
    let name = handlers.heard(&document, &Occasion::Close);
    assert_eq!(name.as_deref(), Some("ThisWorkbook.Workbook_BeforeClose"));
    assert_eq!(handlers.heard(&document, &Occasion::Print), None);

    let (notes, is_refused) = answer(&mut document, vec![Occasion::Close]);
    assert!(is_refused && notes.is_empty());
}

#[test]
fn a_text_answers_opening() {
    let mut document = OpenDocument::blank(DocumentKind::Writer, &OpenOptions::default()).unwrap();
    let project = Project {
        modules: vec![
            module(
                "ThisDocument",
                ModuleKind::Document,
                "Private Sub Document_Open()\n    Debug.Print \"document\"\nEnd Sub\n",
            ),
            module(
                "NewMacros",
                ModuleKind::Procedural,
                "Sub AutoOpen()\n    Debug.Print \"auto\"\nEnd Sub\n",
            ),
        ],
        ..Project::default()
    };
    if let OpenDocument::Writer(own) = &mut document {
        own.session
            .brief(|model| model.macros = Some(Arc::new(project)));
    }
    let (notes, _) = answer(&mut document, vec![Occasion::Open]);
    assert_eq!(notes, ["document", "auto"]);
}
