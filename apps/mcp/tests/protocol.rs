//! Сервер целиком, со стороны клиента.

mod client;

use std::fs;
use std::time::Duration;

use client::{Client, Folder, modern};
use serde_json::{Value, json};

#[test]
fn modern_client_needs_no_handshake() {
    let folder = Folder::new("modern");
    let mut client = Client::start(&folder, &[]);
    let found = client.ask("server/discover", modern(json!({})));
    let result = &found["result"];
    assert_eq!(result["supportedVersions"], json!(["2026-07-28"]));
    assert_eq!(result["resultType"], "complete");
    assert!(
        result["instructions"]
            .as_str()
            .unwrap()
            .contains("office_inspect")
    );
    let list = client.ask("tools/list", modern(json!({})));
    let tools = list["result"]["tools"].as_array().unwrap().clone();
    let names: Vec<_> = tools
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    let expected = [
        "office_capabilities",
        "office_inspect",
        "office_read",
        "office_search",
        "office_spelling",
        "office_preview",
        "office_apply",
        "office_batch",
        "office_verify",
        "office_export",
        "office_merge",
        "office_compare",
        "office_snapshot",
        "office_folder",
        "office_tabs",
        "office_propose",
    ];
    assert_eq!(names, expected);
    for tool in &tools {
        assert_eq!(tool["inputSchema"]["type"], "object");
        let is_writer = [
            "office_apply",
            "office_batch",
            "office_export",
            "office_merge",
            "office_compare",
            "office_folder",
            "office_propose",
        ]
        .contains(&tool["name"].as_str().unwrap());
        assert_eq!(tool["annotations"]["readOnlyHint"], !is_writer);
    }
    assert!(list["result"]["ttlMs"].is_u64());
    let answer = client.call(
        "office_inspect",
        json!({"path": folder.path("in/a.md")}),
        modern,
    );
    assert_eq!(answer["result"]["structuredContent"]["kind"], "markdown");
    let server = &answer["result"]["_meta"]["io.modelcontextprotocol/serverInfo"];
    assert_eq!(server["name"], "rustoffice-mcp");
}

#[test]
fn tool_list_fits_context_in_both_languages() {
    // Описания входят в контекст модели при каждом разговоре.
    let folder = Folder::new("context");
    for language in ["ru", "en"] {
        let mut client = Client::start(&folder, &["--lang", language]);
        let list = client.ask("tools/list", modern(json!({})));
        assert_eq!(list["result"]["tools"].as_array().unwrap().len(), 16);
        let bytes = list.to_string().len();
        assert!(bytes < 24_000, "{language}: {bytes}");
    }
}

#[test]
fn old_client_opens_a_session() {
    let folder = Folder::new("legacy");
    let mut client = Client::start(&folder, &["--lang", "en"]);
    // До открытия сеанса запрос без _meta не к чему отнести.
    assert_eq!(client.ask("tools/list", json!({}))["error"]["code"], -32602);
    assert_eq!(client.ask("ping", json!({}))["result"], json!({}));
    let hello = client.initialize("2025-06-18");
    assert_eq!(hello["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(hello["result"]["capabilities"], json!({"tools": {}}));
    let list = client.ask("tools/list", json!({}));
    assert!(list["result"].get("resultType").is_none());
    assert_eq!(list["result"]["tools"].as_array().unwrap().len(), 16);
    let answer = client.call(
        "office_read",
        json!({"path": folder.path("in/a.md")}),
        |params| params,
    );
    let result = &answer["result"];
    assert_eq!(result["isError"], false);
    let text = result["content"][0]["text"].as_str().unwrap();
    let copy: Value = serde_json::from_str(text).unwrap();
    assert_eq!(copy, result["structuredContent"]);
    // Новый порядок продолжает работать в том же процессе.
    let found = client.ask("server/discover", modern(json!({})));
    assert_eq!(found["result"]["resultType"], "complete");
    let hello = Client::start(&folder, &[]).initialize("2099-01-01");
    assert_eq!(hello["result"]["protocolVersion"], "2025-11-25");
}

#[test]
fn mistakes_go_to_the_right_place() {
    let folder = Folder::new("mistakes");
    let mut client = Client::start(&folder, &[]);
    client.write("{oops");
    let broken = client.read();
    assert_eq!(
        (&broken["id"], &broken["error"]["code"]),
        (&Value::Null, &json!(-32700))
    );
    assert_eq!(
        client.ask("tools/destroy", modern(json!({})))["error"]["code"],
        -32601
    );
    let version = json!({"_meta": {
        "io.modelcontextprotocol/protocolVersion": "1900-01-01",
        "io.modelcontextprotocol/clientCapabilities": {}}});
    let error = client.ask("tools/list", version)["error"].clone();
    assert_eq!(
        (&error["code"], &error["data"]["supported"]),
        (&json!(-32022), &json!(["2026-07-28"]))
    );
    let unknown = client.call("office_shell", json!({}), modern);
    assert_eq!(unknown["error"]["code"], -32602);
    // Ошибки, которые может исправить модель, приходят результатом.
    let mut reason = |tool: &str, arguments: Value| {
        let answer = client.call(tool, arguments, modern);
        assert_eq!(answer["result"]["isError"], true, "{answer}");
        answer["result"]["structuredContent"]["error"]["code"].clone()
    };
    assert_eq!(
        reason(
            "office_read",
            json!({"path": folder.path("in/a.md"), "colour": 1})
        ),
        "invalid_request"
    );
    assert_eq!(
        reason(
            "office_read",
            json!({"path": folder.path("in/a.md"), "language": "de"})
        ),
        "invalid_request"
    );
    assert_eq!(
        reason("office_read", json!({"path": folder.path("secret.md")})),
        "access_denied"
    );
    assert_eq!(
        reason("office_read", json!({"path": folder.path("in/нет.md")})),
        "not_found"
    );
    // Сообщение на языке запроса, даже если сам запрос не разобран.
    let wrong = json!({"path": folder.path("in/a.md"), "language": "en", "colour": 1});
    let answer = client.call("office_read", wrong, modern);
    let message = &answer["result"]["structuredContent"]["error"]["message"];
    let message = message.as_str().unwrap();
    assert!(message.starts_with("the request was not understood"));
    let mut reason = |tool: &str, arguments: Value| {
        let answer = client.call(tool, arguments, modern);
        answer["result"]["structuredContent"]["error"]["code"].clone()
    };
    let write = json!({"new": "markdown", "output": folder.path("in/b.md"), "edits": []});
    assert_eq!(reason("office_apply", write), "access_denied");
    assert!(!folder.0.join("in/b.md").exists());
}

#[test]
fn answers_equal_the_engine() {
    let folder = Folder::new("equal");
    let folders = ro_contract_check::prepare("mcp");
    let mut command = folder.command(&[]);
    command
        .arg("--read")
        .arg(&folders.read)
        .arg("--write")
        .arg(&folders.write);
    command.arg("--state").arg(&folders.state);
    let mut client = Client::spawn(&mut command);
    ro_contract_check::compare(&folders, |step| {
        let tool = format!("office_{}", step.tool);
        let answer = client.call(&tool, step.arguments.clone(), modern);
        let result = &answer["result"];
        let mut structured = result["structuredContent"].clone();
        if step.tool == "snapshot" {
            let block = &result["content"][0];
            assert_eq!(block["type"], "image");
            assert_eq!(block["mimeType"], "image/png");
            assert!(structured.get("data").is_none());
            // Для сравнения с движком возвращаем данные из отдельного блока MCP.
            structured["data"] = block["data"].clone();
        }
        structured
    });
}

#[test]
fn presentation_visual_preview_then_apply() {
    let folder = Folder::new("slides-visual");
    let mut client = Client::start(&folder, &[]);
    let output = folder.path("out/slides.pptx");
    let edits = json!([{"op": "set_text", "at": "#1/title", "text": "Agent presentation"}]);
    let preview = client.call(
        "office_preview",
        json!({
            "new": "slides", "edits": edits, "render_page": 1
        }),
        modern,
    );
    assert_eq!(preview["result"]["isError"], false, "{preview}");
    let image = &preview["result"]["content"][0];
    assert_eq!(image["type"], "image");
    assert_eq!(image["mimeType"], "image/png");
    assert!(!image["data"].as_str().unwrap().is_empty());
    assert_eq!(preview["result"]["structuredContent"]["image"]["data"], "");
    assert!(!folder.0.join("out/slides.pptx").exists());
    let invalid = client.call(
        "office_preview",
        json!({
            "new": "slides", "edits": edits, "render_page": 0
        }),
        modern,
    );
    assert_eq!(invalid["result"]["isError"], true);
    let missing = client.call(
        "office_preview",
        json!({
            "new": "slides", "edits": edits, "render_page": 99999
        }),
        modern,
    );
    assert_eq!(missing["result"]["isError"], true, "{missing}");
    let saved = client.call(
        "office_apply",
        json!({
            "new": "slides", "edits": edits, "output": output, "key": "slides-visual"
        }),
        modern,
    );
    assert_eq!(saved["result"]["isError"], false, "{saved}");
    let before = fs::read(&output).unwrap();
    let stale = client.call(
        "office_preview",
        json!({
            "path": output, "revision": "0".repeat(64), "edits": edits, "render_page": 1
        }),
        modern,
    );
    assert_eq!(stale["result"]["isError"], true);
    assert_eq!(fs::read(&output).unwrap(), before);
    let snapshot = client.call(
        "office_snapshot",
        json!({"path": output, "page": 1}),
        modern,
    );
    assert_eq!(snapshot["result"]["isError"], false, "{snapshot}");
    assert_eq!(image["data"], snapshot["result"]["content"][0]["data"]);
    let read = client.call(
        "office_read",
        json!({"path": output, "at": "#1/title"}),
        modern,
    );
    assert_eq!(read["result"]["isError"], false, "{read}");
    assert!(
        read["result"]["structuredContent"]
            .to_string()
            .contains("Agent presentation")
    );
}

#[test]
fn server_does_not_start_without_folders() {
    let folder = Folder::new("folders");
    let output = folder.command(&["--lang", "ru"]).output().unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    let text = String::from_utf8(output.stderr).unwrap();
    assert!(text.starts_with("rustoffice-mcp: "), "{text}");
    let output = folder.command(&["--read", "нет такой"]).output().unwrap();
    assert_ne!(output.status.code(), Some(0));
    let output = folder
        .command(&["--help", "--lang", "en"])
        .output()
        .unwrap();
    assert!(
        String::from_utf8(output.stdout)
            .unwrap()
            .contains("--write <folder>")
    );
}

#[test]
fn bad_options_do_not_start_stdio_and_keep_the_requested_language() {
    let folder = Folder::new("bad-options");
    for args in [["--typo", "--lang", "en"], ["--lang", "en", "--typo"]] {
        let out = folder.command(&args).output().unwrap();
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty());
        assert_eq!(
            String::from_utf8_lossy(&out.stderr).trim(),
            "rustoffice-mcp: unknown option --typo"
        );
    }
}

#[test]
fn progress_grows_and_belongs_to_the_call() {
    let folder = Folder::new("progress");
    let mut client = Client::start(&folder, &[]);
    let item = |id: &str| json!({"id": id, "new": "markdown", "output": folder.path(&format!("out/{id}.md")), "edits": []});
    let mut params = modern(json!({"name": "office_batch",
        "arguments": {"items": [item("a"), item("b"), item("c")]}}));
    params["_meta"]["progressToken"] = json!("batch");
    client.send(&json!({"jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": params}));
    let mut steps = Vec::new();
    let answer = loop {
        let message = client.read();
        if message["method"] != "notifications/progress" {
            break message;
        }
        assert_eq!(message["params"]["progressToken"], "batch");
        steps.push(message["params"]["progress"].as_f64().unwrap());
    };
    assert!(
        steps.len() == 3 && steps.is_sorted_by(|a, b| a < b),
        "{steps:?}"
    );
    assert_eq!(answer["id"], 5);
    let items = answer["result"]["structuredContent"]["items"]
        .as_array()
        .unwrap();
    assert!(items.iter().all(|item| item["status"] == "done"));
}

#[test]
fn cancelled_call_gets_no_answer() {
    let folder = Folder::new("cancel");
    let mut client = Client::with_slow_ocr(&folder);
    let recognize = json!({"items": [
        {"id": "1", "path": folder.path("in/a.pdf"), "revision": client.revision(&folder.path("in/a.pdf")),
         "output": folder.path("out/a.pdf"), "edits": [
            {"op": "recognize", "page": 1, "rect": [0, 0, 50, 50], "languages": "rus"}]},
        {"id": "2", "new": "markdown", "output": folder.path("out/b.md"), "edits": []},
    ]});
    let params = modern(json!({"name": "office_batch", "arguments": recognize}));
    client.send(&json!({"jsonrpc": "2.0", "id": "slow", "method": "tools/call", "params": params}));
    folder.wait_for("started");
    // Пока идёт распознавание, сервер отвечает на другие вызовы.
    let other = client.call(
        "office_inspect",
        json!({"path": folder.path("in/a.md")}),
        modern,
    );
    assert_eq!(other["result"]["isError"], false);
    client.send(
        &json!({"jsonrpc": "2.0", "method": "notifications/cancelled",
        "params": {"requestId": "slow"}}),
    );
    assert_eq!(
        client.ask("ping", modern(json!({})))["result"]["resultType"],
        "complete"
    );
    assert_eq!(client.finish(), Vec::<Value>::new());
    assert_eq!(fs::read_dir(folder.0.join("out")).unwrap().count(), 0);
}

#[test]
fn closed_input_stops_the_server() {
    let folder = Folder::new("close");
    let mut client = Client::with_slow_ocr(&folder);
    let edits = json!([{"op": "recognize", "page": 1, "rect": [0, 0, 50, 50], "languages": "rus"}]);
    let arguments = json!({"path": folder.path("in/a.pdf"), "revision": client.revision(&folder.path("in/a.pdf")),
        "edits": edits});
    let params = modern(json!({"name": "office_preview", "arguments": arguments}));
    client.send(&json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": params}));
    folder.wait_for("started");
    let start = std::time::Instant::now();
    client.finish();
    assert!(start.elapsed() < Duration::from_secs(10));
}

#[test]
fn single_tab_server_rejects_files_and_other_tabs() {
    let folder = Folder::new("tab-only");
    let mut client = Client::spawn(&mut folder.command(&["--tab", "tab:4"]));
    let discover = client.ask("server/discover", modern(json!({})));
    let instructions = discover["result"]["instructions"].as_str().unwrap();
    assert!(instructions.contains("office_propose"));
    assert!(instructions.contains("office_snapshot"));
    assert!(!instructions.contains("office_apply"));
    let init = client.ask("initialize", json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "test", "version": "1"}}));
    assert_eq!(
        init["result"]["instructions"],
        discover["result"]["instructions"]
    );
    let found = client.ask("tools/list", modern(json!({})));
    let tools = found["result"]["tools"].as_array().unwrap();
    assert!(tools.iter().any(|v| v["name"] == "office_propose"));
    assert!(!tools.iter().any(|v| v["name"] == "office_apply"));
    for path in ["tab:5", "in/a.md"] {
        let reply = client.call("office_read", json!({"path":path}), modern);
        assert_eq!(reply["result"]["isError"], true, "{reply}");
    }
    assert!(
        !folder
            .command(&["--tab", "tab:4", "--read", "in"])
            .output()
            .unwrap()
            .status
            .success()
    );
}
