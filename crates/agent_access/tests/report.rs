//! Месячный отчёт и правила записи: AG01–AG04 на уровне движка.

mod common;

use std::collections::BTreeMap;
use std::fs;

use common::Kit;
use ro_agent_access::{Request, contract::Tool, tools};
use ro_commands::ErrorCode;
use ro_i18n::{Language, Localize};
use serde_json::{Value, json};

fn revision(kit: &Kit, file: &str) -> String {
    let result = kit.run("inspect", json!({"path": kit.path(file)})).unwrap();
    result["revision"].as_str().unwrap().to_owned()
}

/// Содержимое папки: имена и байты.
fn snapshot(kit: &Kit, folder: &str) -> BTreeMap<String, Vec<u8>> {
    let files = fs::read_dir(kit.folder.join(folder)).unwrap().flatten();
    files
        .map(|file| {
            let name = file.file_name().to_string_lossy().into_owned();
            (name, fs::read(file.path()).unwrap_or_default())
        })
        .collect()
}

fn report(kit: &Kit) -> Value {
    let item = |id: &str, file: &str, edits: Value| {
        json!({
            "id": id,
            "path": kit.path(&format!("in/{file}")),
            "revision": revision(kit, &format!("in/{file}")),
            "edits": edits,
            "output": kit.path(&format!("out/{file}")),
            "key": format!("март-{id}"),
        })
    };
    let mut book = item(
        "book",
        "Расчёт.xlsx",
        json!([{"op": "set_cells", "at": "A1", "values": [[4]]}]),
    );
    book["before"] = json!(["C1=37,5"]);
    book["expect"] = json!(["C1=50"]);
    let with_total = |mut item: Value| {
        item["values"] = json!({"{итог}": {"item": "book", "at": "C1"}});
        item
    };
    json!({"schema": "1.0", "items": [
        book,
        with_total(item("text", "Отчёт.docx",
            json!([{"op": "replace_text", "find": "37,5", "with": "{итог}"}]))),
        with_total(item("deck", "Слайды.pptx",
            json!([{"op": "replace_text", "find": "37,5", "with": "{итог}"}]))),
        with_total(item("plan", "План.md", json!([
            {"op": "replace_text", "find": "Итог", "with": "Итог проверен:"},
            {"op": "set_task", "at": "t1", "done": true}]))),
        item("scan", "Счёт.pdf", json!([{"op": "annotate", "page": 1, "shape": "highlight",
            "rect": [38, 74, 110, 30], "text": "Сверено"}])),
    ]})
}

fn statuses(result: &Value) -> Vec<&str> {
    let items = result["items"].as_array().unwrap().iter();
    items.map(|item| item["status"].as_str().unwrap()).collect()
}

#[test]
fn monthly_report_and_its_repetition() {
    let kit = Kit::new("report");
    let sources = snapshot(&kit, "in");
    let request = report(&kit);
    let result = kit.run("batch", request.clone()).unwrap();
    assert_eq!(statuses(&result), ["done"; 5], "{result:#}");
    assert_eq!(result["ok"], true);
    assert_eq!(snapshot(&kit, "in"), sources, "исходники целы");
    for (file, expected) in [
        ("Расчёт.xlsx", "C1=50"),
        ("Отчёт.docx", "p2=Итог месяца: 50"),
        ("Слайды.pptx", "#1/title=Итог 50"),
        ("План.md", "3=- [x] Итог проверен: {итог}"),
        ("Счёт.pdf", "1/1=Total: 50"),
    ] {
        let check = json!({
            "path": kit.path(&format!("out/{file}")),
            "source": kit.path(&format!("in/{file}")),
            "expect": [expected],
        });
        let result = kit.run("verify", check).unwrap();
        assert_eq!(result["ok"], true, "{result:#}");
        let preserved = &result["preserved"];
        assert_eq!(preserved["added_parts"], json!([]), "{file}");
        assert_eq!(preserved["removed_parts"], json!([]), "{file}");
    }
    // Связь оборвалась, агент повторил весь пакет.
    let copies = snapshot(&kit, "out");
    let again = kit.run("batch", request).unwrap();
    let items = again["items"].as_array().unwrap();
    assert!(items.iter().all(|item| item["result"]["repeated"] == true));
    assert_eq!(snapshot(&kit, "out"), copies);
    let events = kit.events.lock().unwrap().join(";");
    assert!(events.contains("0/5 book;book Done;1/5 text"), "{events}");
}

#[test]
fn failed_calculation_skips_dependent_documents() {
    let kit = Kit::new("skip");
    let mut request = report(&kit);
    request["items"][0]["expect"] = json!(["C1=51"]);
    let result = kit.run("batch", request.clone()).unwrap();
    assert_eq!(
        statuses(&result),
        ["failed", "skipped", "skipped", "skipped", "done"]
    );
    let error = &result["items"][0]["error"];
    assert_eq!(error["code"], "verification_failed");
    assert!(error["message"].as_str().unwrap().contains("«51»"));
    let names: Vec<String> = snapshot(&kit, "out").into_keys().collect();
    assert_eq!(names, ["Счёт.pdf"]);
    // После исправления выполняются только незавершённые части.
    request["items"][0]["expect"] = json!(["C1=50"]);
    let result = kit.run("batch", request).unwrap();
    assert_eq!(result["ok"], true);
    assert_eq!(result["items"][4]["result"]["repeated"], true);
    assert_eq!(result["items"][0]["result"]["repeated"], false);
}

#[test]
fn checked_total_must_still_belong_to_the_saved_workbook() {
    let kit = Kit::new("edited-between-items");
    let parsed = Request::parse("batch", report(&kit)).unwrap();
    // После проверки итога другой процесс вернул количество 3.
    let edit = |event: ro_agent_access::Event<'_>| {
        if let ro_agent_access::Event::Item(item) = event
            && item.id == "book"
        {
            fs::copy(kit.path("in/Расчёт.xlsx"), kit.path("out/Расчёт.xlsx")).unwrap();
        }
    };
    let call = ro_agent_access::Call {
        cancel: &kit.cancel,
        report: &edit,
    };
    let response = kit.engine.run(&parsed, &call).unwrap();
    let result = serde_json::to_value(response).unwrap();
    assert_eq!(
        statuses(&result),
        ["done", "failed", "failed", "failed", "done"]
    );
    let current = revision(&kit, "out/Расчёт.xlsx");
    for index in 1..=3 {
        let error = &result["items"][index]["error"];
        assert_eq!(error["code"], "conflict");
        assert_eq!(error["revision"], current);
        assert_eq!(error["reread"], json!(["C1"]));
    }
    let names: Vec<_> = snapshot(&kit, "out").into_keys().collect();
    assert_eq!(names, ["Расчёт.xlsx", "Счёт.pdf"]);
}

#[test]
fn checked_total_must_pass_expectations_on_retry() {
    let kit = Kit::new("retry-expect");
    let mut request = report(&kit);
    let book = &request["items"][0];
    let first = kit.run("batch", json!({"items": [book]})).unwrap();
    assert_eq!(statuses(&first), ["done"]);
    let saved = fs::read(kit.path("out/Расчёт.xlsx")).unwrap();
    // Клиент подтвердил новый ожидаемый итог перед повтором того же пакета.
    request["items"][0]["expect"] = json!(["C1=51"]);
    let result = kit.run("batch", request.clone()).unwrap();
    assert_eq!(
        statuses(&result),
        ["failed", "skipped", "skipped", "skipped", "done"]
    );
    assert_eq!(result["items"][0]["error"]["code"], "verification_failed");
    assert_eq!(fs::read(kit.path("out/Расчёт.xlsx")).unwrap(), saved);
    assert_eq!(snapshot(&kit, "out").len(), 2);
    request["items"][0]["expect"] = json!(["C1=50"]);
    let result = kit.run("batch", request).unwrap();
    assert_eq!(statuses(&result), ["done"; 5]);
    assert_eq!(result["items"][0]["result"]["repeated"], true);
}

#[test]
fn cancelled_batch_reports_every_item() {
    let kit = Kit::new("cancel");
    let request = report(&kit);
    let parsed = Request::parse("batch", request).unwrap();
    let cancel = kit.cancel.clone();
    // Отмена приходит после первого задания.
    let stop = |event: ro_agent_access::Event<'_>| {
        if let ro_agent_access::Event::Item(_) = event {
            cancel.cancel();
        }
    };
    let call = ro_agent_access::Call {
        cancel: &kit.cancel,
        report: &stop,
    };
    let response = kit.engine.run(&parsed, &call).unwrap();
    assert_eq!(response.exit_code(), ErrorCode::Cancelled.exit_code());
    let result = serde_json::to_value(response).unwrap();
    let mut expected = ["cancelled"; 5];
    expected[0] = "done";
    assert_eq!(statuses(&result), expected);
    assert_eq!(snapshot(&kit, "out").len(), 1, "нет временных файлов");
}

#[test]
fn stale_revision_and_foreign_key_are_conflicts() {
    let kit = Kit::new("conflict");
    let path = kit.path("in/План.md");
    let old = revision(&kit, "in/План.md");
    let request = json!({
        "path": path, "revision": old, "key": "k", "output": kit.path("out/План.md"),
        "edits": [{"op": "set_text", "at": "h1", "text": "Отчёт"}],
    });
    fs::write(&path, "# Чужая правка").unwrap();
    for tool in ["preview", "apply"] {
        let error = kit.run(tool, request.clone()).unwrap_err();
        assert_eq!(error.code, ErrorCode::Conflict);
        assert_eq!(error.reread, ["h1"]);
        assert_eq!(error.revision, Some(revision(&kit, "in/План.md")));
    }
    assert!(snapshot(&kit, "out").is_empty());
    let mut fresh = request.clone();
    fresh["revision"] = json!(revision(&kit, "in/План.md"));
    kit.run("preview", fresh.clone()).unwrap();
    assert!(snapshot(&kit, "out").is_empty());
    kit.run("apply", fresh.clone()).unwrap();
    // Тот же ключ с другой правкой.
    let mut other = fresh.clone();
    other["edits"][0]["text"] = json!("Другое");
    let error = kit.run("apply", other.clone()).unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    assert!(error.localize(Language::Russian).contains("«k»"));
    assert!(error.localize(Language::English).contains("\"k\""));
    let code = |request: &Value| kit.run("apply", request.clone()).unwrap_err().code;
    // Без ключа существующая копия тоже не заменяется.
    other["key"] = Value::Null;
    assert_eq!(code(&other), ErrorCode::Conflict);
    // Копию изменили после записи: повтор это замечает.
    fs::write(kit.folder.join("out/План.md"), "испорчено").unwrap();
    assert_eq!(code(&fresh), ErrorCode::Conflict);
    // Копию удалили: запрос выполняется снова.
    fs::remove_file(kit.folder.join("out/План.md")).unwrap();
    assert_eq!(kit.run("apply", fresh).unwrap()["repeated"], false);
}

#[test]
fn reading_in_portions_has_no_gaps() {
    let kit = Kit::new("portions");
    let path = kit.folder.join("in/Большой.md");
    let long = "длинная строка ".repeat(400);
    let mut lines: Vec<String> = (1..=300).map(|line| format!("строка \"{line}\"")).collect();
    lines[150] = long.trim_end().to_owned();
    fs::write(&path, lines.join("\n")).unwrap();
    let mut request = json!({"path": path, "max_bytes": 2048});
    let mut texts: BTreeMap<usize, String> = BTreeMap::new();
    let mut calls = 0;
    loop {
        let result = kit.run("read", request.clone()).unwrap();
        assert!(result.to_string().len() < 2048);
        for item in result["items"].as_array().unwrap() {
            let at: usize = item["at"].as_str().unwrap().parse().unwrap();
            let text = texts.entry(at).or_default();
            let from = item["part_from"].as_u64().unwrap_or(0) as usize;
            assert_eq!(text.chars().count(), from, "нет пропусков и повторов");
            text.push_str(item["text"].as_str().unwrap());
        }
        calls += 1;
        match result["next_cursor"].as_str() {
            Some(cursor) => request["cursor"] = json!(cursor),
            None => break,
        }
    }
    assert!(calls > 5);
    assert_eq!(texts.into_values().collect::<Vec<_>>(), lines);
    // Запрос изменился: старый курсор к нему не подходит.
    request["at"] = json!("1:5");
    let error = kit.run("read", request.clone()).unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidRequest);
    request["at"] = Value::Null;
    fs::write(&path, "другое").unwrap();
    let error = kit.run("read", request).unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
}

#[test]
fn escaped_text_fits_each_page_even_with_a_long_path() {
    let kit = Kit::new("bytes");
    let path = kit
        .folder
        .join("in")
        .join(format!("{}.md", "файл".repeat(25)));
    let line = "🙂\t\"\\\u{1}я".repeat(500);
    fs::write(&path, &line).unwrap();
    let mut request = json!({"path": path, "max_bytes": 1024});
    let mut text = String::new();
    loop {
        let reply = kit.run("read", request.clone()).unwrap();
        assert!(reply.to_string().len() < 1024);
        let item = &reply["items"][0];
        let part = item["text"].as_str().unwrap();
        assert!(!part.is_empty());
        assert_eq!(item["part_from"], text.chars().count());
        text.push_str(part);
        if reply["truncated"] == false {
            break;
        }
        request["cursor"] = reply["next_cursor"].clone();
    }
    assert_eq!(text, line);
}

#[test]
fn search_limits_match_context_without_losing_results() {
    let kit = Kit::new("search-bytes");
    let path = kit.folder.join("in/Проверка.md");
    let lines = (1..=90)
        .map(|i| format!("строка {i} {}", "🙂".repeat(40)))
        .collect::<Vec<_>>();
    fs::write(&path, lines.join("\n")).unwrap();
    let mut request = json!({"path": path, "query":"строка", "max_bytes": 1024});
    let mut found = Vec::new();
    loop {
        let reply = kit.run("search", request.clone()).unwrap();
        assert!(reply.to_string().len() < 1024);
        let matches = reply["matches"].as_array().unwrap();
        assert!(!matches.is_empty());
        for hit in matches {
            found.push(hit["at"].as_str().unwrap().parse::<usize>().unwrap());
        }
        if reply["truncated"] == false {
            break;
        }
        request["cursor"] = reply["next_cursor"].clone();
    }
    assert_eq!(found, (1..=90).collect::<Vec<_>>());

    let long = "пример".repeat(110);
    fs::write(&path, &long).unwrap();
    let mut request = json!({"path":path, "query":long, "max_bytes":1024});
    let error = kit.run("search", request.clone()).unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidRequest);
    for language in Language::ALL {
        assert!(error.localize(language).contains("max_bytes"));
    }
    request["max_bytes"] = json!(4096);
    let answer = kit.run("search", request).unwrap();
    assert_eq!(answer["matches"][0]["context"], long);
}

#[test]
fn search_and_selected_fields() {
    let kit = Kit::new("search");
    let book = kit.path("in/Расчёт.xlsx");
    let found = kit
        .run("search", json!({"path": book, "query": "a1*"}))
        .unwrap();
    assert_eq!(found["matches"].as_array().unwrap().len(), 1);
    let at = found["matches"][0]["at"].as_str().unwrap();
    let request = json!({"path": book, "at": at, "fields": ["formula", "value"]});
    let cell = &kit.run("read", request).unwrap()["items"][0];
    assert_eq!(cell, &json!({"at": at, "formula": "=A1*B1", "value": 37.5}));
    let nothing = kit
        .run("search", json!({"path": book, "query": "нет"}))
        .unwrap();
    assert_eq!(nothing["truncated"], false);
}

#[test]
fn borders_are_the_same_for_every_command() {
    let kit = Kit::new("borders");
    let outside = kit.path("state/чужое.md");
    fs::write(&outside, "секрет").unwrap();
    let source = kit.path("in/План.md");
    let known = revision(&kit, "in/План.md");
    let edits = json!([{"op": "set_text", "at": "h1", "text": "x"}]);
    for (tool, request) in [
        ("inspect", json!({"path": outside})),
        ("read", json!({"path": "../state/чужое.md"})),
        ("search", json!({"path": outside, "query": "секрет"})),
        ("verify", json!({"path": source, "source": outside})),
        (
            "preview",
            json!({"path": outside, "revision": known, "edits": edits}),
        ),
        (
            "apply",
            json!({"path": source, "revision": known, "edits": edits,
            "output": kit.path("in/new.md")}),
        ),
        (
            "apply",
            json!({"new": "markdown", "edits": [], "output": kit.path("state/new.md")}),
        ),
    ] {
        let error = kit.run(tool, request).unwrap_err();
        assert_eq!(error.code, ErrorCode::AccessDenied, "{tool}");
        assert!(!error.to_string().contains("секрет"));
    }
    assert_eq!(snapshot(&kit, "state").len(), 2, "журнал и чужой файл");
}

#[test]
fn requests_and_answers_match_their_schemas() {
    let kit = Kit::new("schemas");
    let names = |schema: &Value| -> Vec<String> {
        let fields = schema["properties"].as_object().unwrap();
        fields.keys().cloned().collect()
    };
    let book = kit.path("in/Расчёт.xlsx");
    let mut apply = json!({
        "path": book, "revision": revision(&kit, "in/Расчёт.xlsx"), "output": kit.path("out/a.xlsx"),
        "edits": [{"op": "set_cells", "at": "A1", "values": [[4]]}], "expect": ["C1=50"],
    });
    let preview = apply.clone();
    let mut batch = json!({"items": [apply.clone()]});
    batch["items"][0]["id"] = json!("1");
    batch["items"][0]["output"] = json!(kit.path("out/b.xlsx"));
    apply["key"] = json!("k");
    let everything = json!({"kind": "sheets", "functions": ["СУММ", "xlookup", "WEBSERVICE"],
        "schemas": ["apply"]});
    for (tool, request) in [
        ("capabilities", everything),
        ("inspect", json!({"path": book})),
        ("read", json!({"path": book, "max_bytes": 1024})),
        ("search", json!({"path": book, "query": "5"})),
        ("spelling", json!({"path": book})),
        ("preview", preview),
        ("apply", apply),
        ("batch", batch),
        (
            "verify",
            json!({"path": book, "source": book, "expect": ["A1=3"]}),
        ),
    ] {
        let tool = Tool::find(tool).unwrap();
        for language in Language::ALL {
            let schema = tool.request_schema(language);
            let known = names(&schema);
            let fields = request.as_object().unwrap().keys();
            assert!(fields.into_iter().all(|name| known.contains(name)));
            // Обязательные поля действительно обязательны.
            for name in schema["required"].as_array().unwrap() {
                let mut partial = request.clone();
                partial
                    .as_object_mut()
                    .unwrap()
                    .remove(name.as_str().unwrap());
                assert!(Request::parse(tool.name, partial).is_err(), "{name}");
            }
        }
        let mut wrong = request.clone();
        wrong["typo"] = json!(1);
        assert!(Request::parse(tool.name, wrong).is_err());
        let answer = kit.run(tool.name, request).unwrap();
        check(&answer, &tool.result_schema(Language::English), tool.name);
    }
    assert_eq!(tools().len(), 16);
}

/// Проверка по подмножеству JSON Schema, которым пользуются наши схемы.
fn check(value: &Value, schema: &Value, place: &str) {
    if let Some(kind) = schema["type"].as_str() {
        let fits = match kind {
            "object" => value.is_object(),
            "array" => value.is_array(),
            "string" => value.is_string(),
            "boolean" => value.is_boolean(),
            "integer" => value.is_u64() || value.is_i64(),
            other => panic!("{place}: {other}"),
        };
        assert!(fits, "{place}: {kind}, получено {value}");
    }
    if let Some(allowed) = schema["enum"].as_array() {
        assert!(allowed.contains(value), "{place}: {value}");
    }
    if let Some(items) = value.as_array() {
        for item in items {
            check(item, &schema["items"], place);
        }
    }
    let (Some(fields), Some(known)) = (value.as_object(), schema["properties"].as_object()) else {
        return;
    };
    for name in schema["required"].as_array().into_iter().flatten() {
        assert!(
            fields.contains_key(name.as_str().unwrap()),
            "{place}.{name}"
        );
    }
    for (name, value) in fields {
        match known.get(name) {
            Some(schema) => check(value, schema, &format!("{place}.{name}")),
            None => assert_ne!(schema["additionalProperties"], false, "{place}.{name}"),
        }
    }
}

#[test]
fn recognition_is_a_normal_edit() {
    if ro_ocr::Engine::find().is_err() {
        eprintln!("Tesseract не установлен, проверка пропущена");
        return;
    }
    let kit = Kit::new("ocr");
    let known = revision(&kit, "in/Счёт.pdf");
    let request = json!({
        "path": kit.path("in/Счёт.pdf"), "revision": known, "output": kit.path("out/Счёт.pdf"),
        "edits": [{"op": "recognize", "page": 1, "rect": [30, 60, 200, 60], "languages": "eng"}],
    });
    // Под областью уже есть текст: второй слой не нужен.
    let error = kit.run("apply", request).unwrap_err();
    assert_eq!(
        (error.code, error.edit),
        (ErrorCode::InvalidRequest, Some(0))
    );
    assert!(snapshot(&kit, "out").is_empty());
}

#[test]
fn recording_comes_from_an_allowed_folder() {
    let kit = Kit::new("media");
    let deck = kit.path("in/deck.pptx");
    let source = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/synthetic/monthly-report/ru/deck.pptx"
    );
    fs::copy(source, &deck).unwrap();
    let sound = kit.path("in/гимн.wav");
    fs::write(&sound, b"RIFF\0\0\0\0WAVEfmt ").unwrap();
    fs::write(kit.folder.join("state/чужой.wav"), b"RIFF\0\0\0\0WAVEfmt ").unwrap();
    let request = |media: &str| {
        json!({
            "path": deck, "revision": revision(&kit, "in/deck.pptx"),
            "output": kit.path("out/deck.pptx"), "key": "звук",
            "edits": [{"op": "add_media", "at": "#2", "media": media, "text": "Гимн компании"}],
        })
    };
    let refused = |media: &str| {
        let error = kit.run("apply", request(media)).unwrap_err();
        assert_eq!(error.edit, Some(0), "{media}");
        error.code
    };
    let foreign = kit.path("state/чужой.wav");
    assert_eq!(refused(&foreign), ErrorCode::AccessDenied);
    assert_eq!(refused(&kit.path("in/План.md")), ErrorCode::Unsupported);
    assert!(snapshot(&kit, "out").is_empty());
    let done = kit.run("apply", request(&sound)).unwrap();
    let at = done["changes"][0]["at"].as_str().unwrap().to_owned();
    let copy = json!({"path": kit.path("out/deck.pptx"), "at": at});
    let copy = kit.run("read", copy).unwrap();
    let item = &copy["items"][0];
    assert_eq!(item["text"], "");
    assert_eq!(item["media"], json!({"kind": "audio", "external": false}));
    assert_eq!(item["description"], "Гимн компании");
}

#[test]
fn image_comes_from_an_allowed_folder() {
    let kit = Kit::new("image");
    let picture = kit.path("in/печать.png");
    fs::write(&picture, ro_fixtures::PICTURE).unwrap();
    let request = |image: &str| {
        json!({
            "path": kit.path("in/Счёт.pdf"), "revision": revision(&kit, "in/Счёт.pdf"),
            "output": kit.path("out/Счёт.pdf"), "key": "печать",
            "edits": [{"op": "add_image", "page": 1, "image": image, "text": "Печать",
                "rect": [100, 200, 60, 60]}],
        })
    };
    let refused = |image: &str| {
        let error = kit.run("apply", request(image)).unwrap_err();
        assert_eq!(error.edit, Some(0), "{image}");
        error.code
    };
    fs::write(kit.folder.join("state/чужое.png"), ro_fixtures::PICTURE).unwrap();
    assert_eq!(
        refused(&kit.path("state/чужое.png")),
        ErrorCode::AccessDenied
    );
    assert_eq!(refused("../state/чужое.png"), ErrorCode::AccessDenied);
    assert_eq!(refused("in/нет.png"), ErrorCode::NotFound);
    assert_eq!(refused(&kit.path("in/План.md")), ErrorCode::Unreadable);
    assert!(snapshot(&kit, "out").is_empty());

    let preview = kit.run("preview", request(&picture)).unwrap();
    // Изображение 240 на 120 точек вписано в квадрат без искажения.
    let change = &preview["changes"][0];
    assert_eq!(change["rect"], json!([100.0, 215.0, 60.0, 30.0]));
    assert!(snapshot(&kit, "out").is_empty());
    assert_eq!(
        kit.run("apply", request(&picture)).unwrap()["repeated"],
        false
    );
    assert_eq!(
        kit.run("apply", request(&picture)).unwrap()["repeated"],
        true
    );
    let copy = json!({"path": kit.path("out/Счёт.pdf"), "at": "1"});
    let copy = kit.run("read", copy).unwrap();
    let items = copy["items"].as_array().unwrap();
    let stamp = items.iter().find(|item| item["shape"] == "stamp").unwrap();
    assert_eq!(
        (&stamp["text"], &stamp["page"]),
        (&json!("Печать"), &json!(1))
    );
    let extracted = kit
        .run(
            "snapshot",
            json!({
                "path":kit.path("out/Счёт.pdf"),"image":stamp["at"]
            }),
        )
        .unwrap();
    assert_eq!(extracted["image"], stamp["at"]);
    assert_eq!(extracted["page"], 1);
    let png = ro_codecs::base64::decode(extracted["data"].as_str().unwrap()).unwrap();
    assert_eq!(&png[16..24], &[0, 0, 0, 240, 0, 0, 0, 120]);
    // Тот же путь с другим изображением — другая правка.
    let mut other = ro_fixtures::PICTURE.to_vec();
    other.push(0);
    fs::write(&picture, other).unwrap();
    let error = kit.run("apply", request(&picture)).unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
}

#[test]
fn writer_picture_respects_access_and_request_key() {
    let kit = Kit::new("writer-picture");
    let request = |image: &str| {
        json!({
 "path":kit.path("in/Отчёт.docx"),"revision":revision(&kit,"in/Отчёт.docx"),
 "output":kit.path("out/Рисунок.docx"),"key":"рисунок",
 "edits":[{"op":"insert_picture","at":"p2","image":image,"text":"График"}]})
    };
    let path = kit.path("in/chart.png");
    fs::write(&path, ro_fixtures::PICTURE).unwrap();
    assert_eq!(
        kit.run("apply", request("../state/chart.png"))
            .unwrap_err()
            .code,
        ErrorCode::AccessDenied
    );
    kit.run("preview", request(&path)).unwrap();
    assert!(snapshot(&kit, "out").is_empty());
    for repeated in [false, true] {
        assert_eq!(
            kit.run("apply", request(&path)).unwrap()["repeated"],
            repeated
        );
    }
}

#[test]
fn picture_replacement_requires_access_and_an_unambiguous_target() {
    let kit = Kit::new("picture-replacement");
    let path = kit.path("in/chart.png");
    fs::write(&path, ro_fixtures::PICTURE).unwrap();
    let mut request = json!({
        "path":kit.path("in/Отчёт.docx"),"revision":revision(&kit,"in/Отчёт.docx"),
        "output":kit.path("out/Замена.docx"),"key":"замена",
        "edits":[{"op":"insert_picture","at":"p2","image":path,"text":"A"},
            {"op":"insert_picture","at":"p2","image":path,"text":"B"},
            {"op":"replace_picture","at":"p2","image":"../state/no.png","fit":"fill"}]});
    assert_eq!(
        kit.run("preview", request.clone()).unwrap_err().code,
        ErrorCode::AccessDenied
    );
    request["edits"][2]["image"] = json!(path);
    assert!(kit.run("preview", request.clone()).is_err());
    request["edits"][2]["occurrence"] = json!(2);
    kit.run("preview", request.clone()).unwrap();
    assert!(snapshot(&kit, "out").is_empty());
    assert_eq!(kit.run("apply", request).unwrap()["repeated"], false);
}

#[test]
fn mail_merge_makes_a_document_per_row() {
    let kit = Kit::new("merge");
    let create = |kind: &str, file: &str, edits: Value| {
        let request = json!({"new": kind, "edits": edits, "output": kit.path(file)});
        kit.run("apply", request).unwrap();
    };
    create(
        "sheets",
        "out/Клиенты.xlsx",
        json!([{"op": "set_cells", "at": "A1",
            "values": [["Имя", "Долг"], ["Ира", 5], ["Олег", 7]]}]),
    );
    create(
        "writer",
        "out/Письмо.docx",
        json!([
            {"op": "insert_after", "at": "p1", "text": "Уважаемый клиент: "},
            {"op": "insert_field", "at": "p2", "code": "MERGEFIELD \"Имя\""},
        ]),
    );
    let request = json!({
        "path": kit.path("out/Письмо.docx"),
        "data": kit.path("out/Клиенты.xlsx"),
        "output": kit.path("out/Письмо {Имя}.docx"),
    });
    let result = kit.run("merge", request.clone()).unwrap();
    assert_eq!(result["count"], 2, "{result:#}");
    let second = kit
        .run("read", json!({"path": kit.path("out/Письмо Олег.docx")}))
        .unwrap();
    assert!(second.to_string().contains("клиент: Олег"), "{second:#}");
    assert_eq!(kit.run("merge", request).unwrap()["repeated"], true);
}

#[test]
fn comparison_is_written_as_tracked_changes() {
    let kit = Kit::new("compare");
    let create = |file: &str, text: &str| {
        let edits = json!([{"op": "insert_after", "at": "p1", "text": text}]);
        let request = json!({"new": "writer", "edits": edits, "output": kit.path(file)});
        kit.run("apply", request).unwrap();
    };
    create("out/a.docx", "Срок до 5 мая\nЦена 10\nПодпись");
    create("out/b.docx", "Срок до 7 июня\nЦена 10\nШтраф 3\nПодпись");
    let request = json!({
        "path": kit.path("out/a.docx"),
        "with": kit.path("out/b.docx"),
        "output": kit.path("out/Отличия.docx"),
        "author": "Юрист",
    });
    let result = kit.run("compare", request.clone()).unwrap();
    assert_eq!(result["insertions"], 2, "{result:#}");
    assert_eq!(result["deletions"], 1);
    let edits = json!([{"op": "resolve_revision", "accept": true}]);
    let accepted = json!({
        "path": kit.path("out/Отличия.docx"),
        "revision": revision(&kit, "out/Отличия.docx"),
        "edits": edits,
        "output": kit.path("out/Принято.docx"),
    });
    kit.run("apply", accepted).unwrap();
    let text = kit
        .run("read", json!({"path": kit.path("out/Принято.docx")}))
        .unwrap()
        .to_string();
    assert!(text.contains("Срок до 7 июня") && text.contains("Штраф 3"));
    assert!(!text.contains("5 мая"));
    assert_eq!(
        kit.run("compare", request).unwrap_err().code,
        ErrorCode::Conflict
    );
}

#[test]
fn other_workbooks_are_read_only_from_allowed_folders() {
    let kit = Kit::new("linked-book");
    let book = kit.path("in/Расчёт.xlsx");
    let known = revision(&kit, "in/Расчёт.xlsx");
    let request = |source: &str, revision: &str| {
        json!({
            "path": book, "revision": known, "output": kit.path("out/Связь.xlsx"),
            "language": "ru", "key": "linked-book",
            "edits": [{"op": "import_cells", "at": "H1", "workbook": source,
                "source_revision": revision, "from": "C1", "linked": true}],
        })
    };
    assert!(kit.run("apply", request("/etc/hosts", &known)).is_err());
    assert!(kit.run("apply", request(&book, "0")).is_err());
    kit.run("apply", request(&book, &known)).unwrap();
    let seen = kit
        .run("inspect", json!({"path": kit.path("out/Связь.xlsx")}))
        .unwrap();
    let outline = seen["outline"].as_array().unwrap();
    assert!(outline.iter().any(|item| item["at"] == "book:1"));
}

#[test]
fn a_template_becomes_a_new_document() {
    let kit = Kit::new("template");
    let known = kit.run("capabilities", json!({"kind": "writer"})).unwrap();
    let name = known["formats"][0]["templates"][0]["name"].clone();
    let output = kit.path("out/Новый.docx");
    let request = json!({"new": name, "edits": [], "output": output});
    kit.run("apply", request).unwrap();
    let read = kit.run("read", json!({"path": output})).unwrap();
    assert!(!read["items"].as_array().unwrap().is_empty());
    let wrong = json!({"new": "нет такого", "edits": [], "output": kit.path("out/a.docx")});
    let error = kit.run("apply", wrong).unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidRequest);
}

#[test]
fn a_page_is_shown_without_files() {
    let kit = Kit::new("snapshot");
    let path = kit.path("in/Расчёт.xlsx");
    let shown = kit.run("snapshot", json!({"path": path})).unwrap();
    assert!(shown.get("image").is_none());
    // Начало файла PNG в Base64.
    assert!(shown["data"].as_str().unwrap().starts_with("iVBORw0KGgo"));
    for wrong in [
        json!({"path": path, "page": 99}),
        json!({"path": path, "dpi": 600}),
        json!({"path": path, "image": "1/i1"}),
    ] {
        assert!(kit.run("snapshot", wrong).is_err());
    }
}

#[test]
fn image_snapshot_checks_the_address_and_revision() {
    let kit = Kit::new("image-snapshot");
    let path = kit.path("in/F01.pdf");
    fs::write(&path, include_bytes!("../../../fixtures/synthetic/F01.pdf")).unwrap();
    let request = json!({"path":path, "image":"3/i1"});
    for (field, value) in [
        ("page", json!(3)),
        ("dpi", json!(96)),
        ("changes", json!("final")),
    ] {
        let mut wrong = request.clone();
        wrong[field] = value;
        let error = kit.run("snapshot", wrong).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidRequest);
    }
    for at in ["1/1", "3/i2", "a99"] {
        let wrong = json!({"path":path, "image":at});
        assert_eq!(
            kit.run("snapshot", wrong).unwrap_err().code,
            ErrorCode::NotFound
        );
    }
    let stale = json!({"path":path, "image":"3/i1", "revision":"00"});
    assert_eq!(
        kit.run("snapshot", stale).unwrap_err().code,
        ErrorCode::Conflict
    );
}

#[test]
fn one_job_covers_a_folder() {
    let kit = Kit::new("folder");
    let folder = kit.path("in");
    let listed = kit.run("folder", json!({"path": folder})).unwrap();
    assert!(listed["files"].as_array().unwrap().len() > 1);
    let request = json!({"path": folder, "match": "*.xlsx", "edits": [], "key": "copies",
        "output": kit.path("out/copies")});
    let done = kit.run("folder", request.clone()).unwrap();
    assert_eq!(done["ok"], true, "{done}");
    // Повтор с тем же ключом не ломается о готовые копии.
    assert_eq!(kit.run("folder", request).unwrap()["ok"], true);
    let both = json!({"path": folder, "edits": [], "format": "pdf", "output": kit.path("out")});
    assert!(kit.run("folder", both).is_err());
}
