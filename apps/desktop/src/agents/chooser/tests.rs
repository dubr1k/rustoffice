//! Запуск из настоящей панели без установленного клиента и без запроса к модели.
use super::Harness;
use crate::app::{App, Start};
use ro_documents::DocumentKind;
use ro_i18n::Language;
use ro_shell::{Panel, TabId, blank};
use ro_stage::{Stage, click};
use std::time::{Duration, Instant};

fn open(app: &mut App) -> TabId {
    let (name, doc) = blank(DocumentKind::Writer, &app.options()).unwrap();
    app.window.open(name, None, doc)
}

fn press(stage: &mut Stage, app: &mut App, label: &str) {
    let at = stage
        .find(label)
        .unwrap_or_else(|| panic!("{label}: {}", stage.text()))
        .center();
    for events in [click(at.x, at.y), Vec::new(), Vec::new()] {
        stage.frame(events, |ui| app.show(ui));
    }
}

#[test]
fn launch_only_shares_the_intended_tab_and_rolls_back_on_failure() {
    let dir = std::env::temp_dir().join(format!(
        "ro-agent-button-{}-{}",
        std::process::id(),
        u64::from_ne_bytes(ro_channel::random().unwrap())
    ));
    std::fs::create_dir(&dir).unwrap();
    let mut stage = Stage::new(1280., 1050.);
    let mut app = App::new(
        &stage.ctx,
        Start {
            folder: Some(dir.clone()),
            files: vec![],
            language: Language::Russian,
            has_system_clipboard: false,
        },
    );
    let tab = open(&mut app);
    let agent = Harness {
        id: "codex",
        name: "Codex",
        path: dir.join("absent"),
        graphical: false,
    };
    app.window.panels.toggle(Panel::Assistant);
    app.agents.chooser.list = Some(vec![agent.clone()]);
    app.agents.chooser.shown = true;
    for _ in 0..4 {
        stage.frame(vec![], |ui| app.show(ui));
    }
    assert!(stage.text().contains("Задание агенту"));
    assert!(!stage.text().contains("Доступ агента к этой вкладке"));
    assert!(app.tabs_for_agents().is_empty());
    let start = "Дать доступ и запустить";
    press(&mut stage, &mut app, start);
    assert!(app.tabs_for_agents().is_empty());
    app.agents.activity.get_mut(&tab).unwrap().task = "Тест".into();
    open(&mut app);
    app.launch_agent(&stage.ctx, tab, agent.clone());
    assert!(app.tabs_for_agents().is_empty());
    app.window.activate(tab);
    for _ in 0..4 {
        stage.frame(vec![], |ui| app.show(ui));
    }
    for manual in [false, true] {
        if manual {
            press(&mut stage, &mut app, "Подключить вручную (MCP)");
            assert!(!app.agents.is_open(tab));
            press(&mut stage, &mut app, "Открыть доступ к вкладке");
            assert!(app.agents.is_open(tab));
        }
        press(
            &mut stage,
            &mut app,
            if manual {
                "Запустить Codex"
            } else {
                start
            },
        );
        let until = Instant::now() + Duration::from_secs(5);
        while app.agents.activity[&tab].run.is_some() {
            assert!(Instant::now() < until);
            stage.frame(vec![], |ui| app.show(ui));
        }
        let activity = &app.agents.activity[&tab];
        assert!(
            activity.reply.contains("Ошибка запуска"),
            "{}",
            stage.text()
        );
        assert_eq!(activity.task, "Тест");
        assert_eq!(app.agents.is_open(tab), manual);
    }
    press(&mut stage, &mut app, "Закрыть доступ");
    assert!(app.tabs_for_agents().is_empty());
    drop(app);
    std::fs::remove_dir_all(dir).unwrap();
}
