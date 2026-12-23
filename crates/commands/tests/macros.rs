//! Код VBA меняется операциями, сохраняется и убирается во всех редакторах.

use ro_commands::{Edit, ErrorCode, items, plan};
use ro_documents::{DocumentKind, OpenDocument, OpenOptions};
use ro_i18n::{Language, Phrase};
use serde_json::{Value, json};

const LANGUAGE: Language = Language::English;
const KINDS: [(DocumentKind, &str, &str); 3] = [
    (DocumentKind::Writer, "docx", "docm"),
    (DocumentKind::Sheets, "xlsx", "xlsm"),
    (DocumentKind::Slides, "pptx", "pptm"),
];

fn blank(kind: DocumentKind) -> OpenDocument {
    OpenDocument::blank(kind, &OpenOptions::default()).unwrap()
}

fn edit(document: &mut OpenDocument, list: Value) -> Result<(), ErrorCode> {
    let edits: Vec<Edit> = serde_json::from_value(list).unwrap();
    let label = Phrase::new("Код", "Code");
    let plan = plan(document, &edits, label, LANGUAGE).map_err(|error| error.code)?;
    plan.apply(document).map_err(|error| error.code)
}

fn code(document: &OpenDocument, at: &str) -> String {
    let found = items(document, Some(at), LANGUAGE).unwrap();
    found.into_iter().map(|own| own.text).collect()
}

fn reopen(document: &OpenDocument, extension: &str) -> OpenDocument {
    let bytes = document.write_as(extension).unwrap();
    OpenDocument::open(bytes, &OpenOptions::default()).unwrap()
}

#[test]
fn code_is_created_saved_changed_and_removed() {
    for (kind, plain, active) in KINDS {
        let mut document = blank(kind);
        let new = json!([{
            "op": "set_macro", "module": "Module1",
            "code": "Sub Hello()\n    MsgBox \"Hi\"\nEnd Sub",
        }]);
        edit(&mut document, new).unwrap();
        assert_eq!(document.plain_extension(), active);
        assert!(!document.fits(plain) && document.write_as(plain).is_err());

        let mut again = reopen(&document, active);
        assert!(again.traits().has_macros);
        assert!(code(&again, "vba:Module1").contains("MsgBox \"Hi\""));
        let change = json!([
            {"op": "set_macro", "module": "Module1", "lines": "2:2", "code": "    MsgBox \"Bye\""},
            {"op": "rename_macro", "module": "Module1", "name": "Greeting"},
            {"op": "set_macro", "module": "Counter", "kind": "class", "code": "Public Total As Long"},
        ]);
        edit(&mut again, change).unwrap();
        let mut last = reopen(&again, active);
        assert!(code(&last, "vba:Greeting").contains("Bye"));
        assert!(code(&last, "vba:Counter").contains("Total"));
        assert!(again.undo());
        assert!(code(&again, "vba:Module1").contains("Hi"));

        edit(&mut last, json!([{"op": "delete_macro", "module": "*"}])).unwrap();
        let clean = reopen(&last, plain);
        assert!(clean.macros().is_none() && !clean.traits().has_macros);
    }
}

#[test]
fn bad_requests_change_nothing() {
    let mut document = blank(DocumentKind::Sheets);
    let missing = json!([{"op": "delete_macro", "module": "Module1"}]);
    assert_eq!(edit(&mut document, missing), Err(ErrorCode::NotFound));
    let letter = json!([{"op": "set_macro", "module": "M", "code": "' \u{1F600}"}]);
    assert_eq!(edit(&mut document, letter), Err(ErrorCode::InvalidRequest));
    let own = json!([
        {"op": "set_macro", "module": "M", "code": ""},
        {"op": "delete_macro", "module": "ThisWorkbook"},
    ]);
    assert_eq!(edit(&mut document, own), Err(ErrorCode::InvalidRequest));
    assert!(document.macros().is_none());
    let mut note = blank(DocumentKind::Markdown);
    let code = json!([{"op": "set_macro", "module": "M", "code": ""}]);
    assert_eq!(edit(&mut note, code), Err(ErrorCode::Unsupported));
}
