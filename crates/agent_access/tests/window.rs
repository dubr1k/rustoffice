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
fn slide_draft_reviews_the_affected_slide_without_modifying_the_tab() {
    let mut document =
        OpenDocument::blank(ro_documents::DocumentKind::Slides, &OpenOptions::default()).unwrap();
    let setup: Vec<ro_commands::Edit> = serde_json::from_value(json!([
        {"op": "add_slide", "after": "#1", "layout": "obj"},
        {"op": "set_text", "at": "#2/title", "text": "Before"}
    ]))
    .unwrap();
    let label = ro_i18n::Phrase::new("Тест", "Test");
    ro_commands::plan(&document, &setup, label, Language::English)
        .unwrap()
        .apply(&mut document)
        .unwrap();
    document.host();
    let mut snapshot_document = document.clone();
    snapshot_document.sketch();
    let revision = document.revision();
    let tab = OpenTab::new(7, snapshot_document, None, b"slide-draft");
    let request: ProposeRequest = serde_json::from_value(json!({
        "path": "tab:7", "revision": tab.revision.to_string(), "key": "visual",
        "edits": [{"op": "set_text", "at": "#2/title", "text": "After"}]
    }))
    .unwrap();
    let engine = Engine::for_tab(tab.clone(), std::path::Path::new("."), Language::English);
    let call = Call {
        cancel: &Cancel::new(),
        report: QUIET,
    };
    let mut draft = engine.draft(&request, &call).unwrap();
    let reviews = draft.visual.as_ref().unwrap().as_ref().unwrap();
    assert_eq!(reviews.count(), 1);
    let visual = reviews.render(0, call.cancel).unwrap();
    assert_eq!(visual.before_page, Some(2));
    assert_eq!(visual.after_page, Some(2));
    assert!(
        visual
            .before
            .as_ref()
            .unwrap()
            .starts_with(b"\x89PNG\r\n\x1a\n")
    );
    assert!(
        visual
            .after
            .as_ref()
            .unwrap()
            .starts_with(b"\x89PNG\r\n\x1a\n")
    );
    assert_ne!(visual.before, visual.after);
    let snapshot = engine
        .run(
            &Request::parse(
                "snapshot",
                json!({
                    "path": "tab:7", "revision": tab.revision.to_string(), "page": 2
                }),
            )
            .unwrap(),
            &call,
        )
        .unwrap();
    let snapshot = serde_json::to_value(snapshot).unwrap();
    let expected = ro_codecs::base64::decode(snapshot["data"].as_str().unwrap()).unwrap();
    assert_eq!(visual.before.as_ref().unwrap(), &expected);
    assert_eq!(document.revision(), revision);
    assert_eq!(tab.document.revision(), revision);

    // Даже не конфликтующая правка делает снимки устаревшими.
    let other: Vec<ro_commands::Edit> = serde_json::from_value(json!([
        {"op": "set_text", "at": "#1/title", "text": "Human edit"}
    ]))
    .unwrap();
    ro_commands::plan(&document, &other, label, Language::English)
        .unwrap()
        .apply(&mut document)
        .unwrap();
    assert!(draft.follow(&document));
    assert!(draft.visual.is_none());
}

#[test]
fn slide_draft_reviews_an_added_slide_without_fabricating_a_before() {
    let document =
        OpenDocument::blank(ro_documents::DocumentKind::Slides, &OpenOptions::default()).unwrap();
    let tab = OpenTab::new(7, document, None, b"slide-structural");
    let request: ProposeRequest = serde_json::from_value(json!({
        "path": "tab:7", "revision": tab.revision.to_string(), "key": "structural",
        "edits": [{"op": "add_slide", "after": "#1", "layout": "obj"}]
    }))
    .unwrap();
    let engine = Engine::for_tab(tab, std::path::Path::new("."), Language::English);
    let call = Call {
        cancel: &Cancel::new(),
        report: QUIET,
    };
    let draft = engine.draft(&request, &call).unwrap();
    let reviews = draft.visual.as_ref().unwrap().as_ref().unwrap();
    assert_eq!(reviews.count(), 1);
    let visual = reviews.render(0, call.cancel).unwrap();
    assert!(visual.before.is_none());
    assert!(visual.before_page.is_none());
    assert_eq!(visual.after_page, Some(2));
    assert!(
        visual
            .after
            .as_ref()
            .unwrap()
            .starts_with(b"\x89PNG\r\n\x1a\n")
    );
    assert!(!draft.plan.changes.is_empty());
}

#[test]
fn slide_reviews_match_by_identity_across_insertions_edits_and_deletions() {
    let mut document =
        OpenDocument::blank(ro_documents::DocumentKind::Slides, &OpenOptions::default()).unwrap();
    let setup: Vec<ro_commands::Edit> = serde_json::from_value(json!([
        {"op":"set_text", "at":"#2/title", "text":"Remove"},
        {"op":"add_slide", "layout":"obj", "title":"Keep"},
        {"op":"add_slide", "layout":"obj", "title":"Edit"}
    ]))
    .unwrap();
    ro_commands::plan(
        &document,
        &setup,
        ro_i18n::Phrase::new("Тест", "Test"),
        Language::English,
    )
    .unwrap()
    .apply(&mut document)
    .unwrap();
    document.host();
    document.sketch();
    let tab = OpenTab::new(7, document, None, b"slide-pairs");
    let request: ProposeRequest = serde_json::from_value(json!({
        "path":tab.address, "revision":tab.revision.to_string(), "key":"pairs",
        "edits":[
            {"op":"delete","at":"#2"},
            {"op":"set_text","at":"#3/title","text":"First edit"},
            {"op":"set_text","at":"#3/title","text":"Final edit"},
            {"op":"add_slide","layout":"obj","title":"Added"}
        ]
    }))
    .unwrap();
    let engine = Engine::for_tab(tab, std::path::Path::new("."), Language::English);
    let cancel = Cancel::new();
    let draft = engine
        .draft(
            &request,
            &Call {
                cancel: &cancel,
                report: QUIET,
            },
        )
        .unwrap();
    let reviews = draft.visual.unwrap().unwrap();
    assert_eq!(reviews.count(), 3);
    let deleted = reviews.render(0, &cancel).unwrap();
    assert_eq!((deleted.before_page, deleted.after_page), (Some(2), None));
    assert!(deleted.before.is_some() && deleted.after.is_none());
    let edited = reviews.render(1, &cancel).unwrap();
    assert_eq!((edited.before_page, edited.after_page), (Some(4), Some(3)));
    assert_ne!(edited.before, edited.after);
    let added = reviews.render(2, &cancel).unwrap();
    assert_eq!((added.before_page, added.after_page), (None, Some(4)));
    assert!(added.before.is_none() && added.after.is_some());
    assert!(reviews.render(3, &cancel).is_err());
    cancel.cancel();
    assert!(reviews.render(1, &cancel).is_err());
}

#[test]
fn theme_review_includes_both_slides_using_the_changed_master() {
    let document =
        OpenDocument::blank(ro_documents::DocumentKind::Slides, &OpenOptions::default()).unwrap();
    let tab = OpenTab::new(7, document, None, b"slide-theme");
    let request: ProposeRequest = serde_json::from_value(json!({
        "path": tab.address, "revision": tab.revision.to_string(), "key": "theme",
        "edits": [{"op": "set_theme", "at": "#1", "theme": "ocean"}]
    }))
    .unwrap();
    let engine = Engine::for_tab(tab, std::path::Path::new("."), Language::English);
    let call = Call {
        cancel: &Cancel::new(),
        report: QUIET,
    };
    let draft = engine.draft(&request, &call).unwrap();
    let reviews = draft.visual.unwrap().unwrap();
    assert_eq!(reviews.count(), 2);
    for page in 1..=2 {
        let pair = reviews.render(page - 1, call.cancel).unwrap();
        assert_eq!(
            (pair.before_page, pair.after_page),
            (Some(page), Some(page))
        );
        assert!(pair.before.is_some() && pair.after.is_some());
    }
}

#[test]
fn slide_draft_keeps_text_when_no_slide_can_be_rendered() {
    let document =
        OpenDocument::blank(ro_documents::DocumentKind::Slides, &OpenOptions::default()).unwrap();
    let tab = OpenTab::new(7, document, None, b"slide-properties");
    let request: ProposeRequest = serde_json::from_value(json!({
        "path": "tab:7", "revision": tab.revision.to_string(), "key": "properties",
        "edits": [{"op": "set_properties", "title": "New title"}]
    }))
    .unwrap();
    let engine = Engine::for_tab(tab, std::path::Path::new("."), Language::English);
    let call = Call {
        cancel: &Cancel::new(),
        report: QUIET,
    };
    let draft = engine.draft(&request, &call).unwrap();
    assert!(matches!(draft.visual, Some(Err(()))));
    assert!(!draft.plan.changes.is_empty());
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
