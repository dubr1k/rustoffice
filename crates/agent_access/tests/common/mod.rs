//! Комплект месячного отчёта в отдельной папке.

use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

use ro_agent_access::{Access, Call, Engine, Event, Failure, Request, Settings};
use ro_codecs::Limits;
use ro_i18n::Language;
use ro_tasks::Cancel;
use serde_json::{Value, json};

pub struct Kit {
    pub folder: PathBuf,
    pub engine: Engine,
    pub cancel: Cancel,
    pub events: Mutex<Vec<String>>,
}

impl Kit {
    pub fn new(name: &str) -> Self {
        let name = format!("ro-agent-{}-{name}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        let _ = fs::remove_dir_all(&folder);
        for part in ["in", "out", "state"] {
            fs::create_dir_all(folder.join(part)).unwrap();
        }
        let folder = fs::canonicalize(folder).unwrap();
        let mut kit = Self {
            engine: Self::engine(&folder, true),
            folder,
            cancel: Cancel::new(),
            events: Mutex::default(),
        };
        kit.fill();
        kit
    }

    /// `has_all` открывает всю папку комплекта, иначе писать можно только в `out`.
    fn engine(folder: &std::path::Path, has_all: bool) -> Engine {
        let part = |name: &str| folder.join(name);
        let write = if has_all {
            folder.to_owned()
        } else {
            part("out")
        };
        let settings = Settings {
            access: Access::limited(&[part("in")], &[write]).unwrap(),
            state: Some(part("state")),
            language: Language::Russian,
            limits: Limits::default(),
            passwords: Vec::new(),
            window: None,
        };
        Engine::new(settings).unwrap()
    }

    /// Создаёт исходники через те же команды, затем закрывает папку `in`.
    fn fill(&mut self) {
        let create = |kind: &str, file: &str, edits: Value| {
            let output = self.path(&format!("in/{file}"));
            let request = json!({"new": kind, "edits": edits, "output": output});
            self.run("apply", request).unwrap();
        };
        create(
            "sheets",
            "Расчёт.xlsx",
            json!([{"op": "set_cells", "at": "A1", "values": [[3, 12.5, "=A1*B1"]]}]),
        );
        fs::write(
            self.folder.join("in/План.md"),
            "# План\r\n\r\n- [ ] Итог {итог}\r\n",
        )
        .unwrap();
        create(
            "writer",
            "Отчёт.docx",
            json!([
                {"op": "insert_after", "at": "p1", "text": "Итог месяца: 37,5\nПодпись"},
            ]),
        );
        create(
            "slides",
            "Слайды.pptx",
            json!([
                {"op": "set_text", "at": "#1/title", "text": "Итог 37,5"},
            ]),
        );
        fs::write(self.folder.join("in/Счёт.pdf"), pdf()).unwrap();
        self.engine = Self::engine(&self.folder, false);
    }

    pub fn path(&self, name: &str) -> String {
        self.folder.join(name).to_string_lossy().into_owned()
    }

    pub fn run(&self, tool: &str, request: Value) -> Result<Value, Failure> {
        let request = Request::parse(tool, request)?;
        let report = |event: Event<'_>| {
            let text = match event {
                Event::Step { done, total, name } => format!("{done}/{total} {name}"),
                Event::Item(item) => format!("{} {:?}", item.id, item.status),
            };
            self.events.lock().unwrap().push(text);
        };
        let call = Call {
            cancel: &self.cancel,
            report: &report,
        };
        let response = self.engine.run(&request, &call)?;
        Ok(serde_json::to_value(response).unwrap())
    }
}

impl Drop for Kit {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

/// Одностраничный PDF со строкой «Total: 50».
fn pdf() -> Vec<u8> {
    let content = "BT /F 24 Tf 40 300 Td (Total: 50) Tj ET";
    let objects = [
        "<</Type/Catalog/Pages 2 0 R>>".to_owned(),
        "<</Type/Pages/Count 1/Kids[3 0 R]>>".into(),
        "<</Type/Page/Parent 2 0 R/MediaBox[0 0 300 400]/Contents 4 0 R/Resources<</Font<</F 5 0 R>>>>>>".into(),
        format!("<</Length {}>>\nstream\n{content}\nendstream", content.len()),
        "<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>".into(),
    ];
    let mut output = String::from("%PDF-1.5\n");
    let mut table = String::from("xref\n0 6\n0000000000 65535 f \n");
    for (index, body) in objects.iter().enumerate() {
        table.push_str(&format!("{:010} 00000 n \n", output.len()));
        output.push_str(&format!("{} 0 obj\n{body}\nendobj\n", index + 1));
    }
    let start = output.len();
    output.push_str(&format!(
        "{table}trailer\n<</Size 6/Root 1 0 R>>\nstartxref\n{start}\n%%EOF"
    ));
    output.into_bytes()
}
