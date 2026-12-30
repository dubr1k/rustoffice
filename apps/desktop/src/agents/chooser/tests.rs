//! Запуск из настоящей панели без установленного клиента и без запроса к модели.
use super::Harness;
use crate::app::{App, Start};
use egui::{Key, Modifiers};
use ro_documents::DocumentKind;
use ro_i18n::Language;
use ro_shell::{Panel, TabId, blank};
use ro_stage::{Stage, click, key, text};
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

fn choose(stage: &mut Stage, app: &mut App, label: &str) {
    use egui::accesskit::{Action, ActionRequest};
    stage.ctx.enable_accesskit();
    stage.frame(vec![], |ui| app.show(ui));
    let tree = stage.accessibility().unwrap();
    let target = tree
        .nodes
        .iter()
        .find(|(_, node)| node.label() == Some(label) && node.supports_action(Action::Click))
        .unwrap_or_else(|| panic!("{label}: {}", stage.text()))
        .0;
    let event = ActionRequest {
        action: Action::Click,
        target_tree: tree.tree_id,
        target_node: target,
        data: None,
    };
    for events in [
        vec![egui::Event::AccessKitActionRequest(event)],
        vec![],
        vec![],
    ] {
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
    press(&mut stage, &mut app, "Исправь опечатки");
    assert_eq!(app.agents.activity[&tab].task, "Исправь опечатки");
    assert!(!stage.text().contains(start));
    choose(&mut stage, &mut app, "Контекст задания");
    press(&mut stage, &mut app, "Весь документ");
    assert!(app.agents.activity[&tab].whole_document);
    choose(&mut stage, &mut app, "Новый чат");
    press(&mut stage, &mut app, "Задание агенту");
    stage.frame(text("Тест"), |ui| app.show(ui));
    stage.frame(key(Key::Enter, Modifiers::SHIFT), |ui| app.show(ui));
    assert_eq!(app.agents.activity[&tab].task, "Тест\n");
    stage.frame(key(Key::Enter, Modifiers::NONE), |ui| app.show(ui));
    stage.frame(vec![], |ui| app.show(ui));
    assert!(stage.text().contains(start));
    assert!(app.tabs_for_agents().is_empty());
    press(&mut stage, &mut app, "Назад в чат");
    open(&mut app);
    app.launch_agent(&stage.ctx, tab, agent.clone());
    assert!(app.tabs_for_agents().is_empty());
    app.window.activate(tab);
    for _ in 0..4 {
        stage.frame(vec![], |ui| app.show(ui));
    }
    for manual in [false, true] {
        if manual {
            choose(&mut stage, &mut app, "Меню чата");
            press(&mut stage, &mut app, "Подключить вручную (MCP)");
            assert!(!app.agents.is_open(tab));
            press(&mut stage, &mut app, "Открыть доступ к вкладке");
            assert!(app.agents.is_open(tab));
        }
        choose(&mut stage, &mut app, "Отправить");
        assert_eq!(app.agents.is_open(tab), manual);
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
        assert_eq!(activity.task, "Тест\n");
        assert_eq!(app.agents.is_open(tab), manual);
    }
    press(&mut stage, &mut app, "Закрыть доступ");
    assert!(app.tabs_for_agents().is_empty());
    drop(app);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn slide_shortcuts_and_long_history_leave_the_composer_in_place() {
    use crate::agents::chat::Focus;
    let dir = std::env::temp_dir().join(format!(
        "ro-slide-chat-{}-{}",
        std::process::id(),
        u64::from_ne_bytes(ro_channel::random().unwrap())
    ));
    std::fs::create_dir(&dir).unwrap();
    for (width, height) in [(880., 600.), (1568., 1026.)] {
        let mut stage = Stage::new(width, height);
        let mut app = App::new(
            &stage.ctx,
            Start {
                folder: Some(dir.clone()),
                files: vec![],
                language: Language::Russian,
                has_system_clipboard: false,
            },
        );
        let (name, doc) = blank(DocumentKind::Slides, &app.options()).unwrap();
        let id = app.window.open(name, None, doc);
        let agent = Harness {
            id: "codex",
            name: "Codex",
            path: "codex".into(),
            graphical: false,
        };
        app.agents.chooser.list = Some(vec![agent.clone()]);
        app.agents.chooser.shown = true;
        app.window.panels.toggle(Panel::Assistant);
        for _ in 0..4 {
            stage.frame(vec![], |ui| app.show(ui));
        }
        let composer = stage.find("Задание агенту").expect("composer");
        let prompt = "Улучши композицию слайда";
        assert!(stage.find(prompt).unwrap().bottom() < composer.top());
        assert!(composer.left() > width / 2. && composer.bottom() < height);
        press(&mut stage, &mut app, prompt);
        let activity = app.agents.activity.get_mut(&id).unwrap();
        assert_eq!(activity.task, prompt);
        let focus = Focus::new(&app.window.tab(id).unwrap().document, None, false);
        activity
            .chat
            .begin(&agent, std::mem::take(&mut activity.task), focus);
        activity
            .chat
            .finish("Предлагаю изменить заголовок.\n".repeat(100));
        for _ in 0..4 {
            stage.frame(vec![], |ui| app.show(ui));
        }
        assert_eq!(stage.find("Задание агенту"), Some(composer));
        assert!(app.tabs_for_agents().is_empty());
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn presentation_brief_is_separate_from_the_source_and_its_agent_chat() {
    let dir = std::env::temp_dir().join(format!(
        "ro-brief-{}-{}",
        std::process::id(),
        u64::from_ne_bytes(ro_channel::random().unwrap())
    ));
    std::fs::create_dir(&dir).unwrap();
    let mut stage = Stage::new(1280., 980.);
    let mut app = App::new(
        &stage.ctx,
        Start {
            folder: Some(dir.clone()),
            files: vec![],
            language: Language::Russian,
            has_system_clipboard: false,
        },
    );
    let source = open(&mut app);
    let revision = app.window.tab(source).unwrap().document.revision();
    let codex = Harness {
        id: "codex",
        name: "Codex",
        path: "codex".into(),
        graphical: false,
    };
    let claude = Harness {
        id: "claude",
        name: "Claude Code",
        path: "claude".into(),
        graphical: false,
    };
    app.agents.chooser.list = Some(vec![codex.clone(), claude.clone()]);
    app.agents.chooser.shown = true;
    app.window.panels.toggle(Panel::Assistant);
    until_visible(&mut stage, &mut app, "Задание агенту");
    press(&mut stage, &mut app, "Исправь опечатки");
    press(&mut stage, &mut app, "Создать презентацию");
    let prepare = "Открыть в новой вкладке";
    press(&mut stage, &mut app, prepare);
    assert_eq!(app.window.active_id(), Some(source));
    press(&mut stage, &mut app, "Назад в чат");
    assert_eq!(app.agents.activity[&source].task, "Исправь опечатки");
    choose(&mut stage, &mut app, "Меню чата");
    press(&mut stage, &mut app, "Создать презентацию");
    for (hint, value) in [
        ("Что важно рассказать?", "Как работает маяк"),
        ("Например, для инвесторов", "Школьники"),
        ("Например, светлый фон, графика", "Морские цвета"),
    ] {
        press(&mut stage, &mut app, hint);
        stage.frame(text(value), |ui| app.show(ui));
        stage.frame(vec![], |ui| app.show(ui));
    }
    press(&mut stage, &mut app, "Атлас");
    press(&mut stage, &mut app, "Без шаблона");
    press(&mut stage, &mut app, prepare);
    let deck = app.window.active_id().unwrap();
    assert_ne!(deck, source);
    let tab = app.window.tab(deck).unwrap();
    assert_eq!(tab.document.kind(), DocumentKind::Slides);
    assert!(tab.source.is_none());
    assert!(!app.agents.activity[&deck].task.contains("Атлас"));
    let draft = &app.agents.activity[&deck];
    assert!(draft.whole_document && draft.run.is_none() && draft.chat.owner().is_none());
    for value in ["Как работает маяк", "Школьники", "Морские цвета"]
    {
        assert!(draft.task.contains(value));
    }
    assert!(!draft.task.contains("Исправь опечатки"));
    assert_eq!(
        app.window.tab(source).unwrap().document.revision(),
        revision
    );
    assert_eq!(app.agents.activity[&source].task, "Исправь опечатки");
    choose(&mut stage, &mut app, "Отправить");
    assert!(stage.text().contains("Дать доступ и запустить"));
    assert!(app.tabs_for_agents().is_empty());

    // Смена клиента в исходной вкладке не меняет ожидающее подтверждение.
    app.window.activate(source);
    stage.frame(vec![], |ui| app.show(ui));
    choose(&mut stage, &mut app, "Выбрать агента");
    press(&mut stage, &mut app, "Claude Code");
    assert!(stage.text().contains("Claude Code"));
    app.window.activate(deck);
    until_visible(&mut stage, &mut app, "Дать доступ и запустить");
    assert!(stage.text().contains("Codex"));
    assert!(!stage.text().contains("Claude Code"));
    app.agents.chooser.list = Some(vec![claude.clone()]);
    stage.frame(vec![], |ui| app.show(ui));
    assert!(!stage.text().contains("Дать доступ и запустить"));
    assert!(stage.text().contains("Прежний агент недоступен"));
    assert!(app.tabs_for_agents().is_empty());

    // Отзыв доступа очищает переписку, но не подставляет клиента соседней вкладки.
    app.agents.chooser.list = Some(vec![codex.clone(), claude]);
    press(&mut stage, &mut app, "Назад в чат");
    choose(&mut stage, &mut app, "Меню чата");
    press(&mut stage, &mut app, "Подключить вручную (MCP)");
    press(&mut stage, &mut app, "Открыть доступ к вкладке");
    assert!(app.agents.is_open(deck));
    let doc = &app.window.tab(deck).unwrap().document;
    let focus = crate::agents::chat::Focus::new(doc, None, true);
    let chat = &mut app.agents.activity.get_mut(&deck).unwrap().chat;
    chat.begin(&codex, "Уточни".into(), focus);
    chat.finish("Вопрос о маяке".into());
    until_visible(&mut stage, &mut app, "Вопрос о маяке");
    press(&mut stage, &mut app, "Закрыть доступ");
    assert!(app.tabs_for_agents().is_empty());
    assert!(stage.text().contains("Codex"));
    assert!(!stage.text().contains("Claude Code"));
    assert!(!stage.text().contains("Вопрос о маяке"));
    assert!(stage.find("Задание агенту").is_some());
    assert_eq!(app.agents.activity[&source].task, "Исправь опечатки");

    // Потеря общего канала завершает все чаты, не меняя выбор во вкладках.
    app.window.activate(source);
    app.share_with_agents(&stage.ctx);
    assert!(app.agents.is_open(source));
    app.agents.close_all();
    assert!(app.tabs_for_agents().is_empty());
    until_visible(&mut stage, &mut app, "Claude Code");
    assert!(stage.find("Задание агенту").is_some());
    app.window.activate(deck);
    until_visible(&mut stage, &mut app, "Codex");

    press(&mut stage, &mut app, "Создать презентацию");
    press(&mut stage, &mut app, "Что важно рассказать?");
    stage.frame(text("Путешествие к Луне"), |ui| {
        app.show(ui)
    });
    press(&mut stage, &mut app, "Орбита");
    assert_eq!(app.window.active_id(), Some(deck));
    press(&mut stage, &mut app, prepare);
    until_visible(&mut stage, &mut app, "Орбита.pptx");
    let tab = app.window.active().unwrap();
    assert_ne!(tab.id(), deck);
    assert!(tab.source.is_none());
    let ro_documents::OpenDocument::Slides(slides) = &tab.document else {
        panic!("ожидалась презентация")
    };
    let model = slides.session.model();
    assert_eq!(model.slides.len(), 4);
    assert_eq!(model.masters[0].theme.name, "Night");
    assert!(model.backdrop(&model.slides[0]).next().is_some());
    let draft = &app.agents.activity[&tab.id()];
    assert_eq!(draft.agent, Some("codex"));
    assert!(draft.task.contains("Путешествие к Луне"));
    assert!(draft.task.contains("Орбита"));
    assert!(!draft.task.contains("маяк"));
    assert!(draft.whole_document && draft.run.is_none() && draft.chat.owner().is_none());
    assert!(app.tabs_for_agents().is_empty());
    choose(&mut stage, &mut app, "Отправить");
    assert!(stage.text().contains("Дать доступ и запустить"));
    assert!(app.tabs_for_agents().is_empty());
    assert_eq!(
        app.window.tab(source).unwrap().document.revision(),
        revision
    );
    drop(app);
    std::fs::remove_dir_all(dir).unwrap();
}

fn slide_review(folder: Option<std::path::PathBuf>) -> (Stage, App, TabId) {
    use crate::agents::Offer;
    use ro_agent_access::{Call, Engine, contract::ProposeRequest, proposal_mark, window::OpenTab};
    use ro_documents::OpenDocument;
    use serde_json::json;

    let stage = Stage::new(1100., 1550.);
    let mut app = App::new(
        &stage.ctx,
        Start {
            folder,
            files: Vec::new(),
            language: Language::Russian,
            has_system_clipboard: false,
        },
    );
    let apply = |document: &mut OpenDocument, change| {
        let edits: Vec<ro_commands::Edit> = serde_json::from_value(change).unwrap();
        ro_commands::plan(
            document,
            &edits,
            ro_i18n::Phrase::new("Тест", "Test"),
            Language::Russian,
        )
        .unwrap()
        .apply(document)
        .unwrap();
    };
    let (name, mut document) = blank(DocumentKind::Slides, &app.options()).unwrap();
    apply(
        &mut document,
        json!([{"op":"add_slide", "after":"#1", "layout":"obj"}]),
    );
    document.host();
    let mut copy = document.clone();
    copy.sketch();
    let id = app.window.open(name, None, document);
    app.window.panels.toggle(Panel::Assistant);
    app.agents.open.insert(id);
    let tab = OpenTab::new(id.value(), copy, None, b"slide-review");
    let request: ProposeRequest = serde_json::from_value(json!({
        "path": tab.address, "revision": tab.revision.to_string(), "key": "title",
        "edits": [
            {"op":"set_text", "at":"#2/title", "text":"Предложенный заголовок"},
            {"op":"add_slide", "after":"#2", "layout":"obj", "title":"Новый слайд"}
        ]
    }))
    .unwrap();
    let engine = Engine::for_tab(tab, std::path::Path::new("."), Language::Russian);
    let draft = engine
        .draft(
            &request,
            &Call {
                cancel: &ro_tasks::Cancel::new(),
                report: &|_| {},
            },
        )
        .unwrap();
    app.agents.offers.insert(
        id,
        Offer {
            draft,
            page: 0,
            preview: Default::default(),
            comment: None,
            mark: proposal_mark(&request),
            key: request.key,
        },
    );
    (stage, app, id)
}

fn until_visible(stage: &mut Stage, app: &mut App, label: &str) {
    let until = Instant::now() + Duration::from_secs(8);
    while stage.find(label).is_none() {
        stage.frame(vec![], |ui| app.show(ui));
        assert!(Instant::now() < until, "{label}: {}", stage.text());
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn narrow_slide_review_shows_both_images_and_drops_them_on_a_live_edit() {
    use serde_json::json;
    let (mut stage, mut app, id) = slide_review(None);
    until_visible(&mut stage, &mut app, "Станет — слайд 2");
    for _ in 0..4 {
        stage.frame(vec![], |ui| app.show(ui));
    }
    let before = stage.find("Было — слайд 2").expect("before");
    let after = stage.find("Станет — слайд 2").expect("proposed");
    assert!(after.top() > before.bottom());
    let images: Vec<_> = stage
        .image_rects()
        .filter(|(_, area)| area.left() >= before.left() - 3. && area.width() > 160.)
        .collect();
    assert_eq!(images.len(), 2);
    assert_ne!(images[0].0, images[1].0);
    assert!(images.iter().all(|(_, area)| area.right() <= 1100.));
    assert!(stage.text().contains("1 из 2"));
    press(&mut stage, &mut app, "Вперёд");
    until_visible(&mut stage, &mut app, "Станет — слайд 3");
    assert!(stage.text().contains("2 из 2"));
    assert!(stage.text().contains("Слайда нет"));
    assert!(!stage.text().contains("Было — слайд 2"));
    assert!(
        !stage
            .image_rects()
            .any(|(id, _)| images.iter().any(|(old, _)| *old == id))
    );
    press(&mut stage, &mut app, "Назад");
    until_visible(&mut stage, &mut app, "Было — слайд 2");
    assert!(!stage.text().contains("Станет — слайд 3"));
    let document = &mut app.window.tab_mut(id).unwrap().document;
    let edits: Vec<ro_commands::Edit> =
        serde_json::from_value(json!([{"op":"set_text", "at":"#1/title", "text":"Моя правка"}]))
            .unwrap();
    ro_commands::plan(
        document,
        &edits,
        ro_i18n::Phrase::new("Тест", "Test"),
        Language::Russian,
    )
    .unwrap()
    .apply(document)
    .unwrap();
    let human_revision = document.revision();
    for _ in 0..3 {
        stage.frame(vec![], |ui| app.show(ui));
    }
    assert!(!stage.text().contains("Станет — слайд"));
    assert!(
        !stage
            .image_rects()
            .any(|(_, area)| area.left() >= before.left() - 3. && area.width() > 160.)
    );
    assert!(stage.text().contains("Предложенный заголовок"));
    press(&mut stage, &mut app, "Отклонить");
    assert!(app.agents.offer(id).is_none());
    assert_eq!(
        app.window.tab(id).unwrap().document.revision(),
        human_revision
    );
}

#[test]
fn feedback_returns_an_editable_draft_without_sending_or_applying() {
    use crate::agents::chat::Focus;
    let dir = std::env::temp_dir().join(format!(
        "ro-revise-{}-{}",
        std::process::id(),
        u64::from_ne_bytes(ro_channel::random().unwrap())
    ));
    std::fs::create_dir(&dir).unwrap();
    let (mut stage, mut app, id) = slide_review(Some(dir.clone()));
    let agent = Harness {
        id: "codex",
        name: "Codex",
        path: dir.join("absent"),
        graphical: false,
    };
    app.agents.chooser.list = Some(vec![agent.clone()]);
    let doc = &app.window.tab(id).unwrap().document;
    let revision = doc.revision();
    let activity = app.agents.activity.entry(id).or_default();
    activity
        .chat
        .begin(&agent, "Улучши".into(), Focus::new(doc, None, false));
    until_visible(&mut stage, &mut app, "Станет — слайд 2");
    press(&mut stage, &mut app, "На доработку");
    press(&mut stage, &mut app, "Вернуть в чат");
    assert!(app.agents.offer(id).is_some());
    press(&mut stage, &mut app, "Отмена");
    press(&mut stage, &mut app, "На доработку");
    stage.frame(text("Сделай короче"), |ui| app.show(ui));
    stage.frame(vec![], |ui| app.show(ui));
    press(&mut stage, &mut app, "Вернуть в чат");
    assert!(app.agents.shows_chat(id));
    assert!(stage.text().contains("Сделай короче"));
    let doc = &app.window.tab(id).unwrap().document;
    assert_eq!(doc.revision(), revision);
    let activity = app.agents.activity.get_mut(&id).unwrap();
    assert!(activity.run.is_none() && !activity.chat.is_pending());
    assert!(activity.task.ends_with("Сделай короче"));
    let next = activity.chat.begin(
        &agent,
        std::mem::take(&mut activity.task),
        Focus::new(doc, None, false),
    );
    let prompt: serde_json::Value = serde_json::from_str(&next).unwrap();
    assert_eq!(prompt["history"][0]["question"], "Улучши");
    assert_eq!(
        prompt["rejected_edits"][0]["proposed"],
        "Предложенный заголовок"
    );
    assert!(
        !prompt["request"]
            .as_str()
            .unwrap()
            .contains("Предложенный заголовок")
    );
    activity.chat.finish("Исправил".into());
    let later = activity
        .chat
        .begin(&agent, "Ещё".into(), Focus::new(doc, None, false));
    assert!(!later.contains("rejected_edits"));
    drop(app);
    std::fs::remove_dir_all(dir).unwrap();
}
