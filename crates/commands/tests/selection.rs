//! Выделение окна и границы, за которые не выходят предложения помощника.

use ro_calc::{Cell, CellKey};
use ro_commands::{Edit, is_within, items, plan, selected};
use ro_documents::{DocumentKind, OpenDocument, OpenOptions};
use ro_i18n::{Language, Phrase};
use serde_json::json;

const LABEL: Phrase = Phrase::new("Помощник", "Assistant");
const RU: Language = Language::Russian;

fn blank(kind: DocumentKind) -> OpenDocument {
    OpenDocument::blank(kind, &OpenOptions::default()).unwrap()
}

fn edit(value: serde_json::Value) -> Edit {
    serde_json::from_value(value).unwrap()
}

fn apply(document: &mut OpenDocument, list: serde_json::Value) {
    let edits: Vec<Edit> = serde_json::from_value(list).unwrap();
    let plan = plan(document, &edits, LABEL, RU).unwrap();
    plan.apply(document).unwrap();
}

/// Какие из правок остаются внутри адресов.
fn within(document: &OpenDocument, scope: &[&str], edits: serde_json::Value) -> Vec<bool> {
    let scope: Vec<String> = scope.iter().map(|at| (*at).to_owned()).collect();
    let edits = edits.as_array().unwrap().iter();
    edits
        .map(|value| is_within(document, &edit(value.clone()), &scope))
        .collect()
}

#[test]
fn writer_table_borders_require_the_whole_table() {
    let bytes = include_bytes!("../../../fixtures/synthetic/W01.docx");
    let doc = OpenDocument::open(bytes.as_slice(), &OpenOptions::default()).unwrap();
    let list = items(&doc, None, RU).unwrap();
    let mut cells = list.iter().filter(|item| item.details.contains_key("cell"));
    let first = &cells.next().unwrap().at;
    let last = &cells.next_back().unwrap().at;
    let change = json!([{"op":"set_table_borders","at":"t1","visible":false}]);
    assert_eq!(within(&doc, &[first], change.clone()), [false]);
    assert_eq!(within(&doc, &[&format!("{first}:{last}")], change), [true]);
}

#[test]
fn writer_selection_names_paragraphs() {
    let mut document = blank(DocumentKind::Writer);
    let first = items(&document, None, RU).unwrap()[0].at.clone();
    apply(
        &mut document,
        json!([{"op": "insert_after", "at": first, "text": "Второй\nТретий"}]),
    );
    let ids: Vec<String> = items(&document, None, RU)
        .unwrap()
        .into_iter()
        .map(|item| item.at)
        .collect();
    let OpenDocument::Writer(opened) = &mut document else {
        unreachable!()
    };
    let [a, b] = [1, 0].map(|index| opened.session.model().paragraphs()[index].id);
    let caret = ro_writer::Selection::caret(ro_writer::Position::new(a, 2));
    opened.session.select(caret);
    assert_eq!(selected(&document), [ids[1].clone()]);
    let OpenDocument::Writer(opened) = &mut document else {
        unreachable!()
    };
    // Выделение снизу вверх называет те же абзацы.
    opened.session.select(ro_writer::Selection {
        anchor: ro_writer::Position::new(a, 2),
        head: ro_writer::Position::new(b, 0),
    });
    let scope = format!("{}:{}", ids[0], ids[1]);
    assert_eq!(selected(&document).join(" "), scope);
    let edits = json!([
        {"op": "set_text", "at": ids[1], "text": "x"},
        {"op": "insert_after", "at": ids[0], "text": "x"},
        {"op": "set_text", "at": ids[2], "text": "x"},
        {"op": "delete", "at": format!("{}:{}", ids[1], ids[2])},
        {"op": "replace_text", "find": "Третий", "with": "x"},
    ]);
    let expected = [true, true, false, false, false];
    assert_eq!(within(&document, &[&scope], edits), expected);
}

#[test]
fn cells_outside_the_selected_range_are_refused() {
    let mut document = blank(DocumentKind::Sheets);
    let OpenDocument::Sheets(opened) = &mut document else {
        unreachable!()
    };
    let sheet = opened.session.model().first_sheet().unwrap();
    let key = |at: &str| CellKey::new(sheet, Cell::parse(at).unwrap());
    let mut selection = ro_sheets::Selection::cell(key("B2"));
    opened.session.select(selection);
    let one = selected(&document);
    selection.anchor = key("C4").cell;
    let OpenDocument::Sheets(opened) = &mut document else {
        unreachable!()
    };
    opened.session.select(selection);
    let many = selected(&document);
    assert_eq!(many, [format!("{}:C4", one[0])]);
    let edits = json!([
        {"op": "set_cells", "at": "C4", "values": [[1]]},
        {"op": "set_cells", "at": "B2:C2", "values": [[1, 2]]},
        // Значения выходят за выделение, хотя начинаются внутри него.
        {"op": "set_cells", "at": "C4", "values": [[1, 2]]},
        {"op": "set_cells", "at": "C4", "values": [[1], [2]]},
        {"op": "fill", "from": "B2", "to": "B2:B4"},
        {"op": "fill", "from": "B2", "to": "B2:B5"},
        {"op": "set_name", "name": "x", "formula": "=B2"},
    ]);
    let expected = [true, true, false, false, true, false, false];
    assert_eq!(within(&document, &[&many[0]], edits), expected);
}

#[test]
fn slide_scope_includes_its_shapes() {
    let document = blank(DocumentKind::Slides);
    let slide = selected(&document);
    let title = format!("{}/title", slide[0]);
    let shapes = items(&document, Some(&slide[0]), RU).unwrap();
    let other = shapes.iter().rfind(|item| item.at.contains('/')).unwrap();
    let edits = json!([
        {"op": "set_text", "at": title, "text": "x"},
        {"op": "set_text", "at": other.at, "text": "x"},
    ]);
    assert_eq!(within(&document, &[&slide[0]], edits.clone()), [true, true]);
    assert_eq!(within(&document, &[&other.at], edits), [false, true]);
}

#[test]
fn markdown_selection_names_lines() {
    let text = "# Заголовок\n\nПервая\nВторая\n";
    let mut document = OpenDocument::open(text.as_bytes(), &OpenOptions::default()).unwrap();
    let OpenDocument::Markdown(opened) = &mut document else {
        panic!("открыт не Markdown");
    };
    let at = text.find("Первая").unwrap();
    opened.session.select(ro_markdown::Selection {
        anchor: at,
        head: text.find("Вторая").unwrap(),
    });
    // Перевод строки выделен, но следующая строка не задета.
    assert_eq!(selected(&document), ["3"]);
    let edits = json!([
        {"op": "set_text", "at": "3", "text": "x"},
        {"op": "insert_after", "at": "3", "text": "x"},
        {"op": "set_text", "at": "3:4", "text": "x"},
        {"op": "set_text", "at": "h1", "text": "x"},
    ]);
    let expected = [true, true, false, false];
    assert_eq!(within(&document, &["3"], edits), expected);
}

#[test]
fn rewritten_paragraph_keeps_formatting_around_the_change() {
    let mut document = blank(DocumentKind::Writer);
    let at = items(&document, None, RU).unwrap()[0].at.clone();
    apply(
        &mut document,
        json!([
            {"op": "set_text", "at": at, "text": "Итог за март"},
            {"op": "format", "at": at, "find": "Итог", "bold": true},
            {"op": "set_text", "at": at, "text": "Итог за апрель"},
        ]),
    );
    let OpenDocument::Writer(opened) = &document else {
        unreachable!()
    };
    let paragraph = &opened.session.model().paragraphs()[0];
    assert_eq!(paragraph.text(), "Итог за апрель");
    let bold = paragraph.content.runs().iter();
    let bold: Vec<_> = bold.map(|run| (run.len, run.format.bold)).collect();
    assert_eq!(bold[0], ("Итог".len(), Some(true)));
    assert_ne!(bold[1].1, Some(true));
}

#[test]
fn pdf_column_is_opt_in_and_only_reports_selected_lines() {
    let source = include_bytes!("../../formats/pdf/tests/samples/columns.pdf");
    let mut doc = OpenDocument::open(source.as_slice(), &OpenOptions::default()).unwrap();
    let mut change =
        json!([{"op":"set_paragraph","at":"1/3","lines":4,"text":"One\nTwo\nThree\nFour"}]);
    let changes: Vec<Edit> = serde_json::from_value(change.clone()).unwrap();
    assert!(plan(&doc, &changes, LABEL, RU).is_err());
    change[0]["column"] = true.into();
    assert_eq!(within(&doc, &["1/3"], change.clone()), [false]);
    let changes: Vec<Edit> = serde_json::from_value(change).unwrap();
    let prepared = plan(&doc, &changes, LABEL, RU).unwrap();
    let at = prepared
        .changes
        .iter()
        .map(|change| change.at.as_str())
        .collect::<Vec<_>>();
    assert_eq!(at, ["1/3", "1/5", "1/7", "1/9"]);
    prepared.apply(&mut doc).unwrap();
    assert!(doc.undo());
    assert!(!doc.is_dirty());
}

#[test]
fn pdf_second_column_requires_the_right_anchor_and_whole_page_scope() {
    let source = include_bytes!("../../formats/pdf/tests/samples/columns.pdf");
    let mut doc = OpenDocument::open(source.as_slice(), &OpenOptions::default()).unwrap();
    let change = json!([{"op":"set_paragraph","at":"1/2","column":true,"next_column":"1/3","lines":3,"text":"One\nTwo\nThree\nFour\nFive"}]);
    assert_eq!(within(&doc, &["1/2"], change.clone()), [false]);
    assert_eq!(within(&doc, &["1"], change.clone()), [true]);
    for (column, next) in [(false, "1/3"), (true, "1/5"), (true, "2/3"), (true, "1/2")] {
        let mut bad = change.clone();
        bad[0]["column"] = column.into();
        bad[0]["next_column"] = next.into();
        let edits: Vec<Edit> = serde_json::from_value(bad).unwrap();
        assert!(plan(&doc, &edits, LABEL, RU).is_err());
    }
    let edits: Vec<Edit> = serde_json::from_value(change).unwrap();
    let prepared = plan(&doc, &edits, LABEL, RU).unwrap();
    let details: Vec<_> = prepared
        .changes
        .iter()
        .map(|one| (one.at.as_str(), one.after.as_str()))
        .collect();
    assert_eq!(
        details,
        [
            ("1/2", "One"),
            ("1/4", "Two"),
            ("1/6", "Three"),
            ("1/3", "Four"),
            ("1/5", "Five"),
            ("1/7", "")
        ]
    );
    assert!(!doc.is_dirty());
    prepared.apply(&mut doc).unwrap();
    assert!(doc.undo());
    assert!(!doc.is_dirty());
}

#[test]
fn pdf_paragraph_needs_page_scope_and_reports_all_three_source_addresses() {
    let source = include_bytes!("../../../fixtures/synthetic/F01.pdf");
    let mut doc = OpenDocument::open(source.as_slice(), &OpenOptions::default()).unwrap();
    let change = json!([{"op":"set_paragraph","at":"1/2","lines":3,"text":"Price: 4\nTotal: 8"}]);
    assert_eq!(within(&doc, &["1/2"], change.clone()), [false]);
    assert_eq!(within(&doc, &["1"], change.clone()), [true]);
    let changes: Vec<Edit> = serde_json::from_value(change).unwrap();
    let prepared = plan(&doc, &changes, LABEL, RU).unwrap();
    let details: Vec<_> = prepared
        .changes
        .iter()
        .map(|change| (change.at.as_str(), change.after.as_str()))
        .collect();
    assert_eq!(
        details,
        [("1/2", "Price: 4"), ("1/3", "Total: 8"), ("1/4", "")]
    );
    assert!(!doc.is_dirty());
    prepared.apply(&mut doc).unwrap();
    assert!(doc.is_dirty());
    assert!(doc.undo());
    assert!(!doc.is_dirty());
}
