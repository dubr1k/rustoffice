//! Программа целиком: потоки, коды завершения и форматы вывода.

mod streams;

use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("ro-cli-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn command(&self, arguments: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_rustoffice"));
        command
            .current_dir(&self.0)
            .env("RUSTOFFICE_LANG", "ru")
            .env("HOME", &self.0)
            .env("LOCALAPPDATA", &self.0)
            .env("XDG_STATE_HOME", self.0.join("state"))
            .args(arguments);
        command
    }

    fn run(&self, arguments: &[&str]) -> Output {
        self.command(arguments).output().unwrap()
    }

    /// Запрос через стандартный ввод.
    fn send(&self, arguments: &[&str], request: &Value) -> Output {
        let mut command = self.command(arguments);
        let pipes = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = pipes.spawn().unwrap();
        let mut input = child.stdin.take().unwrap();
        input.write_all(request.to_string().as_bytes()).unwrap();
        drop(input);
        child.wait_with_output().unwrap()
    }

    fn revision(&self, file: &str) -> String {
        let output = self.run(&["inspect", file, "--json"]);
        json(&output)["revision"].as_str().unwrap().to_owned()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn json(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).expect("в stdout только JSON")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).unwrap()
}

fn code(output: &Output) -> i32 {
    output.status.code().unwrap()
}

#[test]
fn workbook_from_creation_to_verification() {
    let folder = Folder::new("book");
    let create = json!({"new": "sheets", "output": "Расчёт.xlsx", "edits": [
        {"op": "set_cells", "at": "A1", "values": [[3, 12.5, "=A1*B1"]]}]});
    assert_eq!(code(&folder.send(&["apply", "--request", "-"], &create)), 0);
    let request = json!({
        "path": "Расчёт.xlsx", "revision": folder.revision("Расчёт.xlsx"), "key": "март",
        "output": "копии/Расчёт.xlsx", "expect": ["C1=50"],
        "edits": [{"op": "set_cells", "at": "A1", "values": [[4]]}],
    });
    fs::write(folder.0.join("changes.json"), request.to_string()).unwrap();
    let preview = folder.run(&["preview", "--request", "changes.json", "--json"]);
    assert_eq!(json(&preview)["consequences"][0]["after"], "50");
    assert!(!folder.0.join("копии").exists());
    let first = folder.run(&["apply", "--request", "changes.json", "--json"]);
    let second = folder.run(&["apply", "--request", "changes.json", "--json"]);
    assert_eq!((code(&first), code(&second)), (0, 0));
    assert_eq!(json(&first)["repeated"], false);
    assert_eq!(json(&second)["repeated"], true);
    let sheet = json(&folder.run(&["inspect", "копии/Расчёт.xlsx", "--json"]));
    let at = sheet["outline"][0]["at"]
        .as_str()
        .unwrap()
        .replace("A1:C1", "C1");
    let read = folder.run(&["read", "копии/Расчёт.xlsx", "--range", &at, "--json"]);
    let cell = &json(&read)["items"][0];
    assert_eq!(
        (&cell["value"], &cell["formula"]),
        (&json!(50.0), &json!("=A1*B1"))
    );
    let expect = |value: &str| {
        let expected = format!("{at}={value}");
        folder.run(&[
            "verify",
            "копии/Расчёт.xlsx",
            "--expect",
            &expected,
            "--json",
        ])
    };
    assert_eq!(code(&expect("50")), 0);
    let wrong = expect("51");
    assert_eq!(code(&wrong), 6);
    assert_eq!(json(&wrong)["checked"][0]["actual"], "50");
}

#[test]
fn errors_have_stable_codes() {
    let folder = Folder::new("errors");
    fs::write(folder.0.join("a.md"), "# А").unwrap();
    fs::write(
        folder.0.join("old.doc"),
        [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1],
    )
    .unwrap();
    fs::write(folder.0.join("bad.docx"), "PK\u{3}\u{4}").unwrap();
    fs::create_dir(folder.0.join("in")).unwrap();
    fs::write(folder.0.join("in/b.md"), "Б").unwrap();
    // Пути считаются от текущей папки и при ограниченном доступе.
    let inside = folder.run(&["inspect", "in/b.md", "--allow-read", "in"]);
    assert_eq!(code(&inside), 0);
    let cases: [(&[&str], i32, &str); 10] = [
        (&["unknown"], 2, "invalid_request"),
        (&["inspect", "a.md", "--typo"], 2, "invalid_request"),
        (&["inspect", "a.md", "--cursor", "1"], 2, "invalid_request"),
        (&["inspect"], 2, "invalid_request"),
        (&["inspect", "нет.md"], 9, "not_found"),
        (&["inspect", "old.doc"], 3, "unsupported"),
        (&["inspect", "bad.docx"], 10, "unreadable"),
        (&["read", "a.md", "--revision", "00"], 5, "conflict"),
        (
            &["inspect", "a.md", "--allow-read", "in"],
            4,
            "access_denied",
        ),
        (
            &["inspect", "../x.md", "--allow-read", "."],
            4,
            "access_denied",
        ),
    ];
    for (arguments, expected, name) in cases {
        let mut arguments = arguments.to_vec();
        let human = folder.run(&arguments);
        assert_eq!(code(&human), expected, "{arguments:?}");
        assert!(human.stdout.is_empty());
        assert!(text(&human.stderr).starts_with("rustoffice: "));
        arguments.push("--json");
        let machine = folder.run(&arguments);
        assert_eq!(json(&machine)["error"]["code"], name);
    }
}

#[test]
fn page_limits_include_the_json_written_to_stdout() {
    let folder = Folder::new("pages");
    let lines = "найти \"пример\" в тексте 🙂\n".repeat(90);
    fs::write(folder.0.join("file.md"), lines).unwrap();
    for format in ["--json", "--jsonl"] {
        for name in ["read", "search"] {
            let mut query = json!({"path":"file.md", "max_bytes":1024});
            if name == "search" {
                query["query"] = json!("найти");
            }
            let output = folder.send(&[name, "--request", "-", format], &query);
            assert!(output.status.success());
            assert!(output.stdout.len() <= 1024, "{name} {format}");
            assert!(json(&output)["next_cursor"].is_string());
        }
    }
}

#[test]
fn batch_prints_a_line_per_item() {
    let folder = Folder::new("lines");
    let item = |id: &str, expect: &str, after: Value| {
        json!({"id": id, "new": "markdown", "output": format!("{id}.md"), "expect": [expect],
            "after": after, "edits": [{"op": "set_text", "at": "1", "text": id}]})
    };
    let request = json!({"items": [
        item("а", "1=а", json!([])), item("б", "1=другое", json!([])), item("в", "1=в", json!(["б"])),
    ]});
    let output = folder.send(&["batch", "--request", "-", "--jsonl"], &request);
    assert_eq!(code(&output), 8);
    let lines: Vec<Value> = text(&output.stdout)
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let found: Vec<_> = lines
        .iter()
        .map(|line| (&line["id"], &line["status"]))
        .collect();
    let expected = [("а", "done"), ("б", "failed"), ("в", "skipped")];
    let expected = expected.map(|(id, status)| (json!(id), json!(status)));
    assert_eq!(
        found,
        expected.iter().map(|(a, b)| (a, b)).collect::<Vec<_>>()
    );
    assert!(text(&output.stderr).contains("[1/3] а"));
    assert!(folder.0.join("а.md").exists() && !folder.0.join("б.md").exists());
}

#[test]
fn an_unusable_tesseract_is_not_advertised_as_available() {
    let folder = Folder::new("disabled-ocr");
    let program = folder.0.join("not-a-program");
    fs::write(&program, b"").unwrap();
    let output = folder
        .command(&["capabilities", "--json"])
        .env("RUSTOFFICE_TESSERACT", program)
        .output()
        .unwrap();
    assert!(output.status.success());
    let info = &json(&output)["features"]["ocr"];
    assert_eq!(info["available"], false);
    assert!(info.get("version").is_none());
    assert_eq!(info["languages"], json!([]));
    let plain = folder
        .command(&["capabilities", "--lang", "en"])
        .env("RUSTOFFICE_TESSERACT", folder.0.join("not-a-program"))
        .output()
        .unwrap();
    assert!(text(&plain.stdout).contains("OCR: unavailable"));
}

#[test]
fn help_and_texts_follow_the_language() {
    let folder = Folder::new("help");
    let page = |arguments: &[&str]| {
        let output = folder.run(arguments);
        assert_eq!(code(&output), 0);
        text(&output.stdout)
    };
    assert!(page(&["--help"]).contains("Коды завершения: 0 ok, 2 invalid_request"));
    assert!(page(&["--help", "--lang", "en"]).contains("Exit codes"));
    let own = page(&["read", "--help", "--lang", "en"]);
    assert!(own.contains("--cursor <cursor>") && !own.contains("--expect"));
    assert_eq!(page(&["help", "read", "--lang", "en"]), own);
    assert!(page(&["--version"]).contains("RustOffice by dubr1k"));
    let found = page(&[
        "capabilities",
        "--function",
        "ВПР",
        "--kind",
        "sheets",
        "--lang",
        "en",
    ]);
    assert!(found.contains("VLOOKUP / ВПР: evaluated"), "{found}");
    assert_eq!(code(&folder.run(&[])), 2);
    assert_eq!(code(&folder.run(&["--help", "--lang", "de"])), 2);
}

#[test]
fn failures_follow_the_language_of_the_request() {
    let folder = Folder::new("request-language");
    let message = |request: Value| {
        let output = folder.send(&["inspect", "--request", "-", "--json"], &request);
        let answer = json(&output);
        answer["error"]["message"].as_str().unwrap().to_owned()
    };
    // Среда русская, запрос английский.
    let missing = message(json!({"path": "none.md", "language": "en"}));
    assert!(missing.is_ascii(), "{missing}");
    let unknown = message(json!({"path": "none.md", "language": "en", "odd": 1}));
    assert!(unknown.starts_with("the request was not understood"));
    assert!(!message(json!({"path": "none.md"})).is_ascii());
}

#[test]
fn answers_equal_the_engine() {
    let folders = ro_contract_check::prepare("cli");
    ro_contract_check::compare(&folders, |step| {
        let run = |arguments: &[String]| {
            let mut command = Command::new(env!("CARGO_BIN_EXE_rustoffice"));
            command.env("RUSTOFFICE_LANG", "ru").args(arguments);
            command.arg("--json").arg("--allow-read").arg(&folders.read);
            command.arg("--allow-write").arg(&folders.write);
            command.arg("--state").arg(&folders.state);
            json(&command.output().unwrap())
        };
        // Любую команду можно передать запросом, как инструмент MCP.
        let request = folders.state.join("request.json");
        fs::write(&request, step.arguments.to_string()).unwrap();
        let request = ["--request".to_owned(), request.display().to_string()];
        let whole = run(&[&[step.tool.to_owned()][..], &request].concat());
        if step.tool == "export" {
            // Тот же файл уже записан запросом --request.
            let mut repeated = whole.clone();
            repeated["repeated"] = json!(true);
            assert_eq!(repeated, run(&step.command), "{:?}", step.command);
        } else if !["preview", "apply", "batch"].contains(&step.tool) {
            assert_eq!(whole, run(&step.command), "{:?}", step.command);
        }
        whole
    });
}

#[cfg(unix)]
#[test]
fn interrupt_leaves_no_traces() {
    use std::os::unix::fs::PermissionsExt;
    use std::time::{Duration, Instant};

    let folder = Folder::new("interrupt");
    let slow = folder.0.join("tesseract");
    let script = "#!/bin/sh\n[ \"$1\" = --list-langs ] && { echo l; echo rus; exit 0; }\n\
        touch started\nexec sleep 30\n";
    fs::write(&slow, script).unwrap();
    fs::set_permissions(&slow, fs::Permissions::from_mode(0o700)).unwrap();
    fs::write(folder.0.join("a.pdf"), PAGE).unwrap();
    let request = json!({"items": [
        {"id": "1", "path": "a.pdf", "revision": folder.revision("a.pdf"), "output": "out/b.pdf",
         "edits": [{"op": "recognize", "page": 1, "rect": [0, 0, 50, 50], "languages": "rus"}]},
        {"id": "2", "new": "markdown", "output": "out/c.md", "edits": []},
    ]});
    fs::write(folder.0.join("r.json"), request.to_string()).unwrap();
    let mut command = folder.command(&["batch", "--request", "r.json", "--json"]);
    command
        .env("RUSTOFFICE_TESSERACT", &slow)
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let child = command.spawn().unwrap();
    let start = Instant::now();
    while !folder.0.join("started").exists() {
        assert!(start.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(20));
    }
    let signal = Command::new("kill")
        .args(["-INT", &child.id().to_string()])
        .status();
    assert!(signal.unwrap().success());
    let output = child.wait_with_output().unwrap();
    assert!(start.elapsed() < Duration::from_secs(25));
    assert_eq!(code(&output), 7);
    let items = &json(&output)["items"];
    assert_eq!(
        (&items[0]["status"], &items[1]["status"]),
        (&json!("cancelled"), &json!("cancelled"))
    );
    assert!(!folder.0.join("out").exists());
}

/// Пустая страница. Таблица объектов восстанавливается при чтении.
#[cfg(unix)]
const PAGE: &str = "%PDF-1.4
1 0 obj
<</Type/Catalog/Pages 2 0 R>>
endobj
2 0 obj
<</Type/Pages/Count 1/Kids[3 0 R]>>
endobj
3 0 obj
<</Type/Page/Parent 2 0 R/MediaBox[0 0 100 100]>>
endobj
xref
0 4
0000000000 65535 f\x20
0000000009 00000 n\x20
0000000054 00000 n\x20
0000000105 00000 n\x20
trailer
<</Size 4/Root 1 0 R>>
startxref
170
%%EOF";
