//! Сверка изменённых ячеек после обратной записи в XLS и ODS.
mod common;

use common::Kit;
use ro_commands::{ErrorCode, cell_matches_copy};
use ro_documents::OpenDocument;
use ro_i18n::Language;
use serde_json::{Value, json};
use std::fs;

fn request(kit: &Kit, book: &str, ext: &str, edits: Value) -> Value {
    let exported = kit.path(&format!("out/base.{ext}"));
    let source = kit.path(&format!("in/base.{ext}"));
    kit.run("export", json!({"path":kit.path(book), "output":exported}))
        .unwrap();
    fs::copy(exported, &source).unwrap();
    let revision = kit.run("inspect", json!({"path":source})).unwrap()["revision"].clone();
    json!({"path":source, "output":kit.path(&format!("out/copy.{ext}")), "revision":revision, "edits":edits})
}

fn open(path: &str, ext: &str) -> OpenDocument {
    OpenDocument::open_named(fs::read(path).unwrap(), ext, &Default::default()).unwrap()
}

#[test]
fn xls_cannot_replace_a_hidden_formula_with_its_result() {
    let kit = Kit::new("hidden-formula");
    let output = kit.path("out/template.xlsx");
    kit.run(
        "apply",
        json!({"new":"sheets","output":output,"edits":[
            {"op":"set_cells","at":"A1","values":[[3]]},
            {"op":"format","at":"A1","hide_formula":true,"locked":false}
        ]}),
    )
    .unwrap();
    fs::copy(output, kit.path("in/template.xlsx")).unwrap();
    // Указанная строка существует в рабочей книге, но не в BIFF8.
    let change = request(
        &kit,
        "in/template.xlsx",
        "xls",
        json!([
            {"op":"protect_sheet","at":"Лист1"},
            {"op":"set_cells","at":"A1","values":[["=A70000+1"]]}
        ]),
    );
    for operation in ["preview", "apply"] {
        let failure = kit.run(operation, change.clone()).unwrap_err();
        assert_eq!(failure.code, ErrorCode::VerificationFailed, "{failure:?}");
        assert!(!serde_json::to_string(&failure).unwrap().contains("A70000"));
        assert!(!std::path::Path::new(change["output"].as_str().unwrap()).exists());
    }
    // Две корректные скрытые формулы дают одинаковую единицу.
    let updated = |row| {
        let mut supported = change.clone();
        let reference = format!("A{row}");
        let output = kit.path(&format!("out/protected-{row}.xls"));
        supported["output"] = json!(output);
        supported["edits"][1]["values"] = json!([[format!("={reference}+1")]]);
        let result = kit.run("apply", supported).unwrap();
        assert!(!result["changes"].to_string().contains(&reference));
        let copy = open(&output, "xls");
        let items = ro_commands::items(&copy, Some("A1"), Language::Russian).unwrap();
        assert_eq!(items[0].details.get("formula_hidden"), Some(&json!(true)));
        assert!(!items[0].details.contains_key("formula"));
        assert_eq!(items[0].text, "1");
        copy
    };
    assert_eq!(
        cell_matches_copy(&updated(20), &updated(21), "A1", Language::Russian),
        Some(false)
    );
}

#[test]
fn clearing_a_cell_and_replacing_a_formula_survive_both_formats() {
    let kit = Kit::new("clear-cell");
    for ext in ["xls", "ods"] {
        let change = request(
            &kit,
            "in/Расчёт.xlsx",
            ext,
            json!([
                {"op":"set_cells","at":"A1","values":[[null,12.25,"=B1*2"]]}
            ]),
        );
        kit.run("preview", change.clone()).unwrap();
        kit.run("apply", change.clone()).unwrap();
        let copy = kit.path(&format!("in/copy.{ext}"));
        fs::copy(change["output"].as_str().unwrap(), &copy).unwrap();
        let read = |at| kit.run("read", json!({"path":copy,"at":at})).unwrap()["items"].clone();
        assert_eq!(read("A1"), json!([]));
        assert_eq!(read("B1")[0]["value"], 12.25);
        assert_eq!(read("C1")[0]["formula"], "=B1*2");
        let cleared = open(&copy, ext);
        let original = open(change["path"].as_str().unwrap(), ext);
        assert_eq!(
            cell_matches_copy(&cleared, &original, "A1", Language::Russian),
            Some(false)
        );
        assert_eq!(
            cell_matches_copy(&cleared, &cleared, "A1", Language::Russian),
            Some(true)
        );
    }
}

#[test]
fn a_number_rounded_for_display_still_has_to_match() {
    let kit = Kit::new("rounded");
    let rounded = |number| {
        let output = kit.path(&format!("out/value-{number}.xlsx"));
        kit.run(
            "apply",
            json!({"new":"sheets","output":output,"edits":[
                {"op":"set_cells","at":"A1","values":[[number]]},
                {"op":"format","at":"A1","number_format":"0"}
            ]}),
        )
        .unwrap();
        let book = open(&output, "xlsx");
        let items = ro_commands::items(&book, Some("A1"), Language::Russian).unwrap();
        assert_eq!(items[0].text, "1");
        book
    };
    assert_eq!(
        cell_matches_copy(&rounded(1.1), &rounded(1.2), "A1", Language::Russian),
        Some(false)
    );
}
