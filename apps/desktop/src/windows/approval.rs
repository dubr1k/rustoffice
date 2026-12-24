//! Запрос проходит через локальный канал окна так же, как при работе CLI и MCP.
use super::{App, Language, Windows};
use crate::app::Start;
use ro_agent_access::{Access, Call, Engine, Request, Settings};
use ro_stage::{Stage, click, key};
use serde_json::json;
use std::{
    fs, thread,
    time::{Duration, Instant},
};

#[test]
fn proposals_wait_for_review_and_undo_together() {
    let dir = std::env::temp_dir().join(format!(
        "ro-approval-{}-{}",
        std::process::id(),
        u64::from_ne_bytes(ro_channel::random().unwrap())
    ));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("План.md");
    let source = "# План\n\nСверить отчёт\n\nОтправить презентацию\n";
    fs::write(&path, source).unwrap();
    let mut stage = Stage::new(1280., 1050.);
    let mut app = App::new(
        &stage.ctx,
        Start {
            folder: Some(dir.clone()),
            files: vec![path.clone()],
            language: Language::Russian,
            has_system_clipboard: false,
        },
    );
    let until = Instant::now() + Duration::from_secs(20);
    while app.window.active_id().is_none() {
        assert!(Instant::now() < until);
        stage.frame(vec![], |ui| app.show(ui));
    }
    app.share_with_agents(&stage.ctx);
    let mut windows = Windows::new(app);
    for _ in 0..4 {
        stage.frame(vec![], |ui| windows.show(ui));
    }
    let bytes = |w: &Windows| w.main.window.active().unwrap().document.write().unwrap();
    for (button, decision) in [("Отклонить", "rejected"), ("Принять все", "accepted")]
    {
        let folder = dir.clone();
        let reply = thread::spawn(move || {
            let engine = Engine::new(Settings {
                access: Access::limited(std::slice::from_ref(&folder), &[]).unwrap(),
                state: None,
                language: Language::Russian,
                limits: Default::default(),
                passwords: Vec::new(),
                window: Some(folder),
            })
            .unwrap();
            let call = Call {
                cancel: &ro_tasks::Cancel::new(),
                report: &|_| {},
            };
            let run = |tool, args| {
                let request = Request::parse(tool, args).unwrap();
                serde_json::to_value(engine.run(&request, &call).unwrap()).unwrap()
            };
            let path = run("tabs", json!({}))["tabs"][0]["path"].clone();
            let seen = run("inspect", json!({"path": path}));
            run(
                "propose",
                json!({"path": path, "revision": seen["revision"], "key":decision,
                    "edits":[
                        {"op":"replace_text","find":"Сверить отчёт","with":"Сверить отчёт за декабрь"},
                        {"op":"replace_text","find":"Отправить презентацию","with":"Отправить презентацию коллегам"}
                    ]
                }),
            )
        });
        let mut clicked = false;
        while !reply.is_finished() {
            assert!(Instant::now() < until, "{}", stage.text());
            let mut events = vec![];
            if !clicked && let Some(rect) = stage.find(button) {
                let text = stage.text();
                assert!(text.contains("Было") && text.contains("Станет"), "{text}");
                assert!(text.contains("за декабрь") && text.contains("коллегам"));
                assert_eq!(bytes(&windows), source.as_bytes());
                let at = rect.center();
                events = click(at.x, at.y);
                clicked = true;
            }
            stage.frame(events, |ui| windows.show(ui));
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(reply.join().unwrap()["decision"], decision);
        if decision == "accepted" {
            let text = String::from_utf8(bytes(&windows)).unwrap();
            assert!(text.contains("за декабрь") && text.contains("коллегам"));
            stage.frame(key(egui::Key::Z, egui::Modifiers::COMMAND), |ui| {
                windows.show(ui)
            });
        }
        assert_eq!(bytes(&windows), source.as_bytes());
        assert_eq!(fs::read_to_string(&path).unwrap(), source);
    }
    drop(windows);
    fs::remove_dir_all(dir).unwrap();
}
