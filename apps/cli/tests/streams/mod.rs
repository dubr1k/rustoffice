//! Сценарий клиента, который объединяет stdout и stderr команды.

use super::{Folder, code, json, text};
use serde_json::Value;
use std::fs;

#[test]
fn quiet_json_keeps_batch_output_parseable_when_the_client_combines_streams() {
    for (name, format) in [("quiet-batch", "--json"), ("quiet-lines", "--jsonl")] {
        let folder = Folder::new(name);
        let request = json!({"items":[
            {"id":"a","new":"markdown","output":"a.md","edits":[{"op":"set_text","at":"1","text":"А"}]},
            {"id":"b","new":"markdown","output":"b.md","edits":[{"op":"set_text","at":"1","text":"Б"}]}
        ]});
        let out = folder.send(&["batch", format, "--quiet", "--request", "-"], &request);
        assert_eq!(code(&out), 0, "{}", text(&out.stderr));
        assert!(out.stderr.is_empty());
        let items = if format == "--json" {
            json(&out)["items"].as_array().unwrap().clone()
        } else {
            text(&out.stdout)
                .lines()
                .map(|line| serde_json::from_str(line).unwrap())
                .collect()
        };
        assert_eq!(items.len(), 2);
        for (item, id) in items.iter().zip(["a", "b"]) {
            assert_eq!(item["id"], id);
            assert_eq!(item["status"], "done");
            assert!(folder.0.join(format!("{id}.md")).is_file());
        }
    }
}

#[test]
fn quiet_preserves_errors_and_exit_codes_in_both_languages() {
    let folder = Folder::new("quiet-errors");
    for lang in ["ru", "en"] {
        let help = folder.run(&["batch", "--help", "--lang", lang]);
        assert!(text(&help.stdout).contains("--quiet"));
        for format in ["--json", "--jsonl"] {
            for (file, want) in [("missing.md", 9), ("--typo", 2)] {
                let args = ["inspect", file, "--lang", lang, format];
                let normal = folder.run(&args);
                let mut args = args.to_vec();
                args.push("--quiet");
                let quiet = folder.run(&args);
                assert_eq!((code(&normal), code(&quiet)), (want, want));
                assert!(!normal.stderr.is_empty() && quiet.stderr.is_empty());
                assert_eq!(json(&normal), json(&quiet));
                assert!(json(&quiet)["error"]["message"].is_string());
            }
        }
        let text_only = folder.run(&["inspect", "missing.md", "--lang", lang, "--quiet"]);
        assert_eq!(code(&text_only), 9);
        assert!(text_only.stdout.is_empty() && !text_only.stderr.is_empty());
    }
    let file = folder.run(&["inspect", "--json", "--", "--quiet"]);
    assert_eq!(code(&file), 9);
    assert!(!file.stderr.is_empty());
}

#[test]
fn usage_errors_keep_the_language_and_format_but_never_run_the_command() {
    let folder = Folder::new("bad-options");
    for args in [
        &["--typo", "--lang=en", "--jsonl", "--quiet"][..],
        &["--quiet", "--lang", "en", "--jsonl", "--typo"],
        &[
            "--typo", "--jsonl", "--lang", "en", "--quiet", "--", "--lang", "ru",
        ],
    ] {
        let out = folder.run(args);
        assert_eq!(code(&out), 2);
        assert!(out.stderr.is_empty());
        assert_eq!(json(&out)["error"]["message"], "unknown option --typo");
        assert_eq!(text(&out.stdout).lines().count(), 1);
    }
    // Значения других ключей и имена файлов не управляют потоками.
    for args in [
        &["--typo", "--json", "--expect", "--quiet"][..],
        &["--typo", "--json", "--", "--quiet"],
    ] {
        let out = folder.run(args);
        assert_eq!(code(&out), 2);
        assert!(text(&out.stderr).starts_with("rustoffice: "));
    }
    for args in [
        &[
            "apply",
            "--typo",
            "--quiet",
            "--json",
            "--request",
            "bad.json",
        ][..],
        &[
            "apply",
            "--lang",
            "en",
            "--lang",
            "ru",
            "--quiet",
            "--json",
            "--request",
            "bad.json",
        ],
    ] {
        let req = json!({"new":"markdown","output":"blocked.md","edits":[{"op":"set_text","at":"1","text":"А"}]});
        fs::write(folder.0.join("bad.json"), req.to_string()).unwrap();
        let out = folder.run(args);
        assert_eq!(code(&out), 2);
        assert!(out.stderr.is_empty());
        assert_eq!(json(&out)["error"]["code"], "invalid_request");
        assert!(!folder.0.join("blocked.md").exists());
    }
}

#[test]
fn quiet_jsonl_keeps_failed_and_skipped_items() {
    let folder = Folder::new("quiet-partial");
    let request = json!({"items":[
        {"id":"a","new":"markdown","output":"a.md","edits":[{"op":"set_text","at":"1","text":"А"}],"expect":["1=Б"]},
        {"id":"b","new":"markdown","output":"b.md","edits":[],"after":["a"]}
    ]});
    let out = folder.send(&["batch", "--quiet", "--request", "-", "--jsonl"], &request);
    assert_eq!(code(&out), 8);
    assert!(out.stderr.is_empty());
    let rows: Vec<Value> = text(&out.stdout)
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["status"], "failed");
    assert_eq!(rows[1]["status"], "skipped");
    assert!(!folder.0.join("a.md").exists() && !folder.0.join("b.md").exists());
}
