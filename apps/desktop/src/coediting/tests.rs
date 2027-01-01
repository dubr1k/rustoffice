//! Диалог ведущего с настоящим сервером. Вводим только синтетические данные.
use std::time::{Duration, Instant};

use egui::Event;
use ro_coediting::Invite;
use ro_documents::DocumentKind;
use ro_i18n::Language;
use ro_relay::Server;
use ro_shell::{TabId, Theme};
use ro_stage::{Stage, click};

use crate::{App, Start};

struct Desk {
    stage: Stage,
    app: App,
    tab: TabId,
}

impl Desk {
    fn new(language: Language, theme: Theme) -> Self {
        let stage = Stage::new(1080., 740.);
        let mut app = App::new(
            &stage.ctx,
            Start {
                folder: None,
                files: vec![],
                language,
                has_system_clipboard: false,
            },
        );
        app.window.theme = theme;
        let (name, doc) = ro_shell::blank(DocumentKind::Markdown, &app.options()).unwrap();
        let tab = app.window.open(name, None, doc);
        let mut desk = Self { stage, app, tab };
        desk.show();
        desk
    }

    fn show(&mut self) {
        self.app.show_coediting();
        self.send(Vec::new());
    }

    fn send(&mut self, events: Vec<Event>) {
        for input in [events, Vec::new(), Vec::new()] {
            self.stage.frame(input, |ui| self.app.show(ui));
        }
    }

    fn press(&mut self, label: &str) -> Option<String> {
        let at = self
            .stage
            .find(label)
            .unwrap_or_else(|| panic!("нет «{label}»"))
            .center();
        self.stage.frame(click(at.x, at.y), |ui| self.app.show(ui));
        let copied = self.stage.copied();
        self.send(Vec::new());
        copied
    }

    fn wait_for(&mut self, text: &str) {
        let deadline = Instant::now() + Duration::from_secs(12);
        while !self.stage.text().contains(text) {
            assert!(Instant::now() < deadline, "не дождались «{text}»");
            std::thread::sleep(Duration::from_millis(5));
            self.send(Vec::new());
        }
    }
}

fn server() -> Server {
    Server::start(([127, 0, 0, 1], 0).into(), [0xab; 32]).unwrap()
}

fn profile(server: &Server, hex: &str) -> String {
    format!(
        "rustoffice-relay://{}#{}",
        server.local_addr(),
        hex.repeat(32)
    )
}

#[test]
fn failed_registration_keeps_the_document_and_a_retry_shares_invitations_only() {
    let server = server();
    let mut desk = Desk::new(Language::Russian, Theme::Light);
    let id = desk.app.window.tab(desk.tab).unwrap().document.id();
    desk.send(vec![Event::Paste(profile(&server, "ef"))]);
    assert!(!desk.stage.text().contains(&"ef".repeat(32)));
    desk.press("Начать");
    desk.wait_for("Проверьте ключ");
    assert!(!desk.app.coediting.has(desk.tab));
    assert_eq!(desk.app.window.tab(desk.tab).unwrap().document.id(), id);
    assert!(!desk.stage.text().contains("Приглашение читать"));
    desk.press("Очистить");
    desk.send(vec![Event::Paste(profile(&server, "ab"))]);
    assert!(desk.stage.text().contains(&server.local_addr().to_string()));
    assert!(!desk.stage.text().contains(&"ab".repeat(32)));
    desk.press("Запомнить до закрытия окна");
    desk.press("Начать");
    desk.wait_for("Приглашение править");
    let read = desk.press("Приглашение читать").unwrap();
    assert!(
        desk.stage
            .text()
            .contains("Скопировано приглашение на чтение")
    );
    let edit = desk.press("Приглашение править").unwrap();
    assert!(
        desk.stage
            .text()
            .contains("Скопировано приглашение на правку")
    );
    assert_ne!(read, edit);
    for code in [&read, &edit] {
        assert!(!code.contains(&"ab".repeat(32)));
        assert_eq!(
            Invite::read(code).unwrap().endpoint(),
            server.local_addr().to_string()
        );
    }
    desk.press("Закончить для всех");
    desk.show();
    assert!(desk.stage.text().contains(&server.local_addr().to_string()));
    desk.press("Забыть профиль");
    desk.press("Закрыть");
    desk.show();
    assert!(!desk.stage.text().contains(&server.local_addr().to_string()));
    desk.press("У меня есть приглашение");
    desk.send(vec![Event::Paste(edit.clone())]);
    assert!(desk.stage.text().contains(&server.local_addr().to_string()));
    assert!(!desk.stage.text().contains(&edit));
}

#[test]
fn closing_the_dialog_by_default_forgets_the_profile() {
    let server = server();
    let mut desk = Desk::new(Language::English, Theme::Dark);
    assert!(desk.stage.text().contains("RustOffice Relay"));
    desk.send(vec![Event::Paste(profile(&server, "ab"))]);
    desk.press("Start");
    desk.wait_for("Invitation to read");
    desk.press("End for everyone");
    desk.show();
    assert!(!desk.stage.text().contains(&server.local_addr().to_string()));
    desk.send(vec![Event::Paste("127.0.0.1:1234".into())]);
    desk.press("Start");
    assert!(!desk.app.coediting.has(desk.tab));
    assert!(desk.stage.text().contains("rustoffice-relay://"));
}
