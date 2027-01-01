//! Одинаковая запись копий через общий движок CLI и MCP.
mod common;

use common::Kit;
use serde_json::json;
use std::fs;

#[test]
fn explicit_same_format_copies_preserve_source_and_reopen() {
    let kit = Kit::new("same-format");
    for (input, formats, marker) in [
        ("Отчёт.docx", ["doc", "odt"], "Итог"),
        ("Расчёт.xlsx", ["xls", "ods"], "3"),
        ("Слайды.pptx", ["ppt", "odp"], "Итог"),
    ] {
        for ext in formats {
            let exported = kit.path(&format!("out/base.{ext}"));
            let source = kit.path(&format!("in/base.{ext}"));
            kit.run(
                "export",
                json!({"path":kit.path(&format!("in/{input}")), "output":exported}),
            )
            .unwrap();
            fs::copy(&exported, &source).unwrap();
            let bytes = fs::read(&source).unwrap();
            let before = kit.run("inspect", json!({"path":source})).unwrap();
            let output = kit.path(&format!("out/edited.{ext}"));
            let op = if marker == "3" {
                json!({"op":"set_cells","at":"A1","values":[[8]]})
            } else {
                json!({"op":"replace_text","find":marker,"with":"Проверка"})
            };
            let request = json!({"path":source,"output":output,"revision":before["revision"],
                "key":format!("copy-{ext}"),"edits":[op]});
            let preview = kit.run("preview", request.clone()).unwrap();
            assert!(!std::path::Path::new(&output).exists());
            let result = kit.run("apply", request.clone()).unwrap();
            assert_eq!(result["changes"], preview["changes"]);
            assert_eq!(kit.run("apply", request).unwrap()["repeated"], true);
            assert_eq!(bytes, fs::read(&source).unwrap());
            let copy = kit.path(&format!("in/edited.{ext}"));
            fs::copy(&output, &copy).unwrap();
            let read = kit.run("read", json!({"path":copy})).unwrap();
            let text = if marker == "3" {
                "8"
            } else {
                "Проверка"
            };
            assert!(
                read["items"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|item| item["text"].as_str().is_some_and(|s| s.contains(text))),
                "{ext}: {read}"
            );
            assert!(!result["warnings"].as_array().unwrap().is_empty());
        }
    }
}

#[test]
fn same_format_requires_a_matching_source_and_verified_result() {
    let kit = Kit::new("same-format-refused");
    let source = kit.path("in/Расчёт.xlsx");
    let ext = kit.path("out/base.ods");
    let output = kit.path("out/copy.ods");
    let input = kit.path("in/base.ods");
    let revision = kit.run("inspect", json!({"path":source})).unwrap()["revision"].clone();
    let mut request = json!({"path":source, "output":output, "revision":revision,
        "edits":[{"op":"set_cells","at":"A1","values":[[8]]}]});
    assert!(kit.run("apply", request.clone()).is_err());
    kit.run("export", json!({"path":source,"output":ext}))
        .unwrap();
    fs::copy(ext, &input).unwrap();
    request["path"] = json!(input);
    request["revision"] = kit.run("inspect", json!({"path":input})).unwrap()["revision"].clone();
    for invalid in ["xlt", "ots", "xls"] {
        let path = kit.path(&format!("out/refused.{invalid}"));
        request["output"] = json!(path);
        assert!(kit.run("apply", request.clone()).is_err());
        assert!(!std::path::Path::new(&path).exists());
    }
    request["output"] = json!(output);
    request["expect"] = json!(["A1=9"]);
    assert_eq!(
        kit.run("preview", request.clone()).unwrap()["checked"][0]["ok"],
        false
    );
    assert!(kit.run("apply", request.clone()).is_err());
    assert!(!std::path::Path::new(&output).exists());
    request["expect"] = json!(["A1=8"]);
    assert_eq!(kit.run("apply", request).unwrap()["checked"][0]["ok"], true);
}

#[test]
fn imported_inline_scripts_are_detected_before_copying_the_converted_model() {
    let kit = Kit::new("inline-script");
    let source = kit.path("in/active.fodt");
    let output = kit.path("out/copy.odt");
    let bytes = r#"<office:document xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"
      xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0"
      office:mimetype="application/vnd.oasis.opendocument.text">
      <office:scripts><office:script office:language="Basic"/></office:scripts>
      <office:body><office:text><text:p>Before</text:p></office:text></office:body>
    </office:document>"#;
    fs::write(&source, bytes).unwrap();
    let info = kit.run("inspect", json!({"path":source})).unwrap();
    let request = json!({"path":source,"output":output,"revision":info["revision"],
        "edits":[{"op":"replace_text","find":"Before","with":"After"}]});
    for op in ["preview", "apply"] {
        let failure = kit.run(op, request.clone()).unwrap_err();
        assert_eq!(failure.code, ro_commands::ErrorCode::Unsupported);
    }
    assert_eq!(info["has_macros"], true);
    assert!(!std::path::Path::new(&output).exists());
    assert_eq!(fs::read_to_string(source).unwrap(), bytes);
}
