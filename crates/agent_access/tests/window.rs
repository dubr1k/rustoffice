//! Вкладка, открытая агенту: окно изображает этот же тест.

use std::fs;
use std::path::PathBuf;

use ro_agent_access::contract::{Decision, ProposeRequest, TabInfo, TabsResult};
use ro_agent_access::window::{Ask, GREETING, MAX_MESSAGE, MEETING, OpenTab, RECORD, answer};
use ro_agent_access::{Access, Call, Engine, Failure, Request, Response, Settings};
use ro_channel::Door;
use ro_codecs::Limits;
use ro_commands::ErrorCode;
use ro_documents::{OpenDocument, OpenOptions};
use ro_i18n::Language;
use ro_tasks::Cancel;
use serde_json::{Value, json};

const QUIET: &dyn Fn(ro_agent_access::Event<'_>) = &|_| {};

struct Kit {
    folder: PathBuf,
    engine: Engine,
    _door: Door,
}

impl Kit {
    fn new(name: &str) -> Self {
        Self::with_document(
            name,
            OpenDocument::open_named(
                "# План\n\n- [ ] Позвонить\n".as_bytes().to_vec(),
                "md",
                &OpenOptions::default(),
            )
            .unwrap(),
        )
    }

    fn with_document(name: &str, document: OpenDocument) -> Self {
        let name = format!("ro-agent-window-{}-{name}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        let tab = OpenTab::new(7, document, None, b"launch");
        let door = Door::open(GREETING, MEETING, move |mut peer| {
            let ask = Ask::read(&peer.receive(MAX_MESSAGE).unwrap()).unwrap();
            peer.send(&answer(serve(&tab, &ask))).unwrap();
        })
        .unwrap();
        door.record().replace(&folder.join(RECORD)).unwrap();
        let engine = Engine::new(Settings {
            access: Access::limited(std::slice::from_ref(&folder), &[]).unwrap(),
            state: None,
            language: Language::Russian,
            limits: Limits::default(),
            passwords: Vec::new(),
            window: Some(folder.clone()),
        })
        .unwrap();
        Self {
            folder,
            engine,
            _door: door,
        }
    }

    fn run(&self, tool: &str, request: Value) -> Result<Value, Failure> {
        let call = Call {
            cancel: &Cancel::new(),
            report: QUIET,
        };
        let response = self.engine.run(&Request::parse(tool, request)?, &call)?;
        Ok(serde_json::to_value(response).unwrap())
    }
}

impl Drop for Kit {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

fn serve(tab: &OpenTab, ask: &Ask) -> Result<Response, Failure> {
    let call = Call {
        cancel: &Cancel::new(),
        report: QUIET,
    };
    let engine = Engine::for_tab(tab.clone(), &ask.folder, Language::Russian);
    match ask.request()? {
        Request::Tabs(_) => Ok(Response::Tabs(TabsResult {
            tabs: vec![TabInfo {
                path: tab.address.clone(),
                name: "План".into(),
                kind: "markdown".into(),
                active: true,
                unsaved: true,
                file: None,
            }],
            note: None,
        })),
        Request::Propose(request) => {
            let request: ProposeRequest = request;
            let draft = engine.draft(&request, &call)?;
            Ok(Response::Propose(draft.result(Decision::Accepted)))
        }
        request => engine.run(&request, &call),
    }
}

#[test]
fn an_open_tab_is_read_and_edited_through_the_window() {
    let kit = Kit::new("tab");
    let listed = kit.run("tabs", json!({})).unwrap();
    let path = listed["tabs"][0]["path"].clone();
    assert_eq!(path, "tab:7");
    let seen = kit.run("inspect", json!({"path": path})).unwrap();
    let found = kit.run("search", json!({"path": path, "query": "Позвонить"}));
    assert_eq!(found.unwrap()["matches"].as_array().unwrap().len(), 1);
    let mut request = json!({"path": path, "revision": seen["revision"], "key": "call",
        "edits": [{"op": "replace_text", "find": "Позвонить", "with": "Написать"}]});
    let done = kit.run("propose", request.clone()).unwrap();
    assert_eq!(done["decision"], "accepted", "{done}");
    assert_eq!(done["changes"].as_array().unwrap().len(), 1);
    request["revision"] = "0".repeat(64).into();
    let error = kit.run("propose", request).unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
}

#[test]
fn slide_tab_preview_renders_without_changing_the_tab() {
    let document =
        OpenDocument::blank(ro_documents::DocumentKind::Slides, &OpenOptions::default()).unwrap();
    let kit = Kit::with_document("slide-preview", document);
    let seen = kit.run("inspect", json!({"path": "tab:7"})).unwrap();
    let preview = kit
        .run(
            "preview",
            json!({
                "path": "tab:7", "revision": seen["revision"], "render_page": 1,
                "edits": [{"op": "set_text", "at": "#1/title", "text": "Draft"}]
            }),
        )
        .unwrap();
    assert_eq!(preview["image"]["mime_type"], "image/png");
    assert!(!preview["image"]["data"].as_str().unwrap().is_empty());
    let after = kit.run("inspect", json!({"path": "tab:7"})).unwrap();
    assert_eq!(seen["revision"], after["revision"]);
    assert!(!after.to_string().contains("Draft"));
}

#[test]
fn file_commands_do_not_take_tabs() {
    let kit = Kit::new("files");
    let output = kit.folder.join("a.pdf").to_string_lossy().into_owned();
    let error = kit.run("export", json!({"path": "tab:7", "output": output}));
    assert_eq!(error.unwrap_err().code, ErrorCode::InvalidRequest);
    let error = kit.run("inspect", json!({"path": "tab:8"})).unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidRequest);
}

#[test]
fn without_a_window_the_list_explains_itself() {
    let mut kit = Kit::new("absent");
    fs::remove_file(kit.folder.join(RECORD)).unwrap();
    let listed = kit.run("tabs", json!({})).unwrap();
    assert_eq!(listed["tabs"], json!([]));
    let note = listed["note"].as_str().unwrap();
    assert!(note.contains("Подключить вручную (MCP)"));
    assert!(note.contains("Открыть доступ к вкладке"));
    kit.engine = Engine::new(Settings {
        window: None,
        ..kit.engine.settings().clone()
    })
    .unwrap();
    let error = kit.run("inspect", json!({"path": "tab:7"})).unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
}

#[test]
fn bound_client_does_not_follow_reused_tab_numbers() {
    let mut first = Kit::new("bound");
    first.engine.bind_window();
    let request = json!({"path":"tab:7"});
    first.run("inspect", request.clone()).unwrap();
    let second = Kit::new("another");
    second
        ._door
        .record()
        .replace(&first.folder.join(RECORD))
        .unwrap();
    assert_eq!(
        first.run("inspect", request).unwrap_err().code,
        ErrorCode::NotFound
    );
}
