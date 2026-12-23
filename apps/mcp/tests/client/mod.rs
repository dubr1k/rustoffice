//! Простой клиент MCP и папка с документами.

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

/// Пустая страница.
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

/// Папка `in` открыта для чтения, `out` — для записи.
pub struct Folder(pub PathBuf);

impl Folder {
    pub fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("ro-mcp-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(path.join("in")).unwrap();
        fs::create_dir_all(path.join("out")).unwrap();
        fs::write(path.join("in/a.md"), "# Отчёт\n\n- [ ] Проверить\n").unwrap();
        fs::write(path.join("in/a.pdf"), PAGE).unwrap();
        fs::write(path.join("secret.md"), "секрет").unwrap();
        Self(path)
    }

    pub fn command(&self, arguments: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_rustoffice-mcp"));
        command
            .current_dir(&self.0)
            .env("RUSTOFFICE_LANG", "ru")
            .env("HOME", &self.0)
            .env("LOCALAPPDATA", &self.0)
            .env("XDG_STATE_HOME", self.0.join("state"))
            .args(arguments);
        command
    }

    /// Полный путь: рабочую папку сервера клиент не знает.
    pub fn path(&self, name: &str) -> String {
        self.0.join(name).to_str().unwrap().to_owned()
    }

    pub fn wait_for(&self, name: &str) {
        let start = Instant::now();
        while !self.0.join(name).exists() {
            assert!(start.elapsed() < Duration::from_secs(20));
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Дополняет параметры полями нового порядка.
pub fn modern(mut params: Value) -> Value {
    params["_meta"] = json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {},
        "io.modelcontextprotocol/clientInfo": {"name": "test", "version": "1"},
    });
    params
}

pub struct Client {
    child: Child,
    input: Option<ChildStdin>,
    output: BufReader<ChildStdout>,
    next: u64,
}

impl Client {
    pub fn start(folder: &Folder, arguments: &[&str]) -> Self {
        Self::spawn(
            folder
                .command(&["--read", "in", "--write", "out"])
                .args(arguments),
        )
    }

    /// Распознавание, которое не кончается само.
    pub fn with_slow_ocr(folder: &Folder) -> Self {
        let slow = slow_tesseract(&folder.0);
        let mut command = folder.command(&["--read", "in", "--write", "out"]);
        Self::spawn(command.env("RUSTOFFICE_TESSERACT", slow))
    }

    pub fn spawn(command: &mut Command) -> Self {
        let pipes = command.stdin(Stdio::piped()).stdout(Stdio::piped());
        let mut child = pipes.spawn().unwrap();
        Self {
            input: child.stdin.take(),
            output: BufReader::new(child.stdout.take().unwrap()),
            child,
            next: 0,
        }
    }

    pub fn write(&mut self, line: &str) {
        let input = self.input.as_mut().unwrap();
        writeln!(input, "{line}").unwrap();
    }

    pub fn send(&mut self, message: &Value) {
        self.write(&message.to_string());
    }

    pub fn read(&mut self) -> Value {
        let mut line = String::new();
        self.output.read_line(&mut line).unwrap();
        serde_json::from_str(&line).expect("в stdout только сообщения протокола")
    }

    pub fn ask(&mut self, method: &str, params: Value) -> Value {
        self.next += 1;
        let id = self.next;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        let answer = self.read();
        assert_eq!(answer["id"], id);
        answer
    }

    pub fn call(&mut self, tool: &str, arguments: Value, era: fn(Value) -> Value) -> Value {
        self.ask(
            "tools/call",
            era(json!({"name": tool, "arguments": arguments})),
        )
    }

    pub fn initialize(&mut self, version: &str) -> Value {
        let answer = self.ask(
            "initialize",
            json!({"protocolVersion": version, "capabilities": {},
                "clientInfo": {"name": "test", "version": "1"}}),
        );
        self.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        answer
    }

    pub fn revision(&mut self, path: &str) -> String {
        let answer = self.call("office_inspect", json!({"path": path}), modern);
        let revision = &answer["result"]["structuredContent"]["revision"];
        revision.as_str().unwrap().to_owned()
    }

    /// Закрывает ввод и возвращает всё, что сервер успел дописать.
    pub fn finish(&mut self) -> Vec<Value> {
        drop(self.input.take());
        let rest = self.output.by_ref().lines();
        let rest = rest
            .map(|line| serde_json::from_str(&line.unwrap()).unwrap())
            .collect();
        assert!(self.child.wait().unwrap().success());
        rest
    }
}

/// Поддельный Tesseract знает русский язык, а распознавание сам не заканчивает.
/// О начале работы сообщает файл `started` в рабочей папке.
#[cfg(unix)]
fn slow_tesseract(folder: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;

    let slow = folder.join("tesseract");
    let script = "#!/bin/sh\n[ \"$1\" = --list-langs ] && { echo l; echo rus; exit 0; }\n\
        touch started\nexec sleep 30\n";
    fs::write(&slow, script).unwrap();
    fs::set_permissions(&slow, fs::Permissions::from_mode(0o700)).unwrap();
    slow
}

/// В Windows цикл идёт внутри самого cmd.exe. Дочерний процесс вроде `timeout`
/// унаследовал бы каналы и пережил завершение подделки.
#[cfg(windows)]
fn slow_tesseract(folder: &Path) -> PathBuf {
    let slow = folder.join("tesseract.cmd");
    let script = "@echo off\r\nif \"%~1\"==\"--list-langs\" (\r\n  echo l\r\n  echo rus\r\n  exit /b 0\r\n)\r\n\
        type nul > started\r\n:wait\r\ngoto wait\r\n";
    fs::write(&slow, script).unwrap();
    slow
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
