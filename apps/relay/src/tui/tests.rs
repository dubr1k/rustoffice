use std::fs;
use std::path::PathBuf;

use ratatui::{Terminal, backend::TestBackend};

use super::*;

struct Sandbox(PathBuf);

impl Sandbox {
    fn new() -> Self {
        let path =
            std::env::temp_dir().join(format!("ro-panel-{:016x}", getrandom::u64().unwrap()));
        fs::create_dir(&path).unwrap();
        Self(path.join("relay.conf"))
    }

    fn home(&self) -> Dashboard<'_> {
        Config::new("office.example:7443", Some("127.0.0.1:7443"))
            .unwrap()
            .save(&self.0, None)
            .unwrap();
        Dashboard::open(&self.0, Language::Ru, false).unwrap()
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(self.0.parent().unwrap());
    }
}

impl Dashboard<'_> {
    fn press(&mut self, code: KeyCode) -> bool {
        self.event(Event::Key(KeyEvent::new(code, KeyModifiers::NONE)))
    }

    fn screen(&self, w: u16, h: u16) -> String {
        let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
        term.draw(|f| view::draw(self, f)).unwrap();
        let buffer = term.backend().buffer();
        let mut output = String::new();
        for y in 0..h {
            for x in 0..w {
                output.push_str(buffer[(x, y)].symbol());
            }
            output.push('\n');
        }
        output
    }
}

#[test]
fn wizard_switches_languages_without_losing_input_and_waits_for_confirmation() {
    let dir = Sandbox::new();
    let mut d = Dashboard::open(&dir.0, Language::Ru, true).unwrap();
    assert!(d.screen(54, 16).contains("Публичный адрес"));
    d.event(Event::Paste("team.example".into()));
    d.press(KeyCode::F(2));
    let en = d.screen(80, 24);
    assert!(en.contains("Public address") && en.contains("team.example"));
    d.press(KeyCode::Enter);
    assert!(d.screen(54, 16).contains("Listen address"));
    d.press(KeyCode::Enter);
    let review = d.screen(48, 16);
    assert!(review.contains("team.example:7443") && review.contains("0.0.0.0:7443"));
    d.event(Event::Paste("y".into()));
    d.press(KeyCode::Enter);
    assert!(!dir.0.exists());
    d.press(KeyCode::Esc);
    d.event(Event::Paste("127.0.0.1:8000".into()));
    d.press(KeyCode::Enter);
    d.press(KeyCode::F(2));
    assert!(d.press(KeyCode::Char('д')));
    let config = Config::load(&dir.0).unwrap();
    assert_eq!(config.listen.to_string(), "127.0.0.1:8000");
    assert_eq!(config.profile.endpoint(), "team.example:7443");
    assert!(Dashboard::open(&dir.0, Language::Ru, true).is_err());
}

#[test]
fn fields_handle_editing_and_reject_pasted_commands_and_secrets() {
    let dir = Sandbox::new();
    let mut d = Dashboard::open(&dir.0, Language::En, true).unwrap();
    for invalid in [
        "localhost\ny",
        "rustoffice-relay://example.org:7443#hidden",
        "домен",
        "\x1b[2J",
    ] {
        d.event(Event::Paste(invalid.into()));
        assert!(matches!(d.notice, Some((false, _))));
        assert!(!d.screen(54, 16).contains("hidden"));
    }
    d.event(Event::Paste("bad:0".into()));
    d.press(KeyCode::Enter);
    assert!(d.screen(54, 16).contains("65535"));
    d.event(Event::Key(KeyEvent::new(
        KeyCode::Char('u'),
        KeyModifiers::CONTROL,
    )));
    d.event(Event::Paste("x[::2]".into()));
    for key in [
        KeyCode::Home,
        KeyCode::Delete,
        KeyCode::End,
        KeyCode::Left,
        KeyCode::Backspace,
        KeyCode::Char('1'),
        KeyCode::Right,
        KeyCode::Tab,
        KeyCode::Enter,
    ] {
        d.press(key);
    }
    let review = d.screen(80, 24);
    assert!(review.contains("[::1]:7443") && review.contains("[::]:7443"));
    assert!(d.event(Event::Key(KeyEvent::new(
        KeyCode::Char('c'),
        KeyModifiers::CONTROL
    ))));
    assert!(!dir.0.exists());
}

#[test]
fn service_actions_are_scoped_and_translated_in_small_and_large_windows() {
    let dir = Sandbox::new();
    let mut d = dir.home();
    d.press(KeyCode::Char('7'));
    assert!(matches!(d.page, Page::Home));
    assert!(!d.screen(80, 24).contains("Остановить службу"));
    d.service = State::Restarting;
    assert!(d.screen(80, 24).contains("Автоперезапуск"));
    assert!(d.screen(80, 24).contains("Остановить службу"));
    d.service = State::Running;
    d.needs_restart = true;
    d.press(KeyCode::Up);
    assert_eq!(d.selection, 6);
    for (w, h) in [(48, 16), (54, 16), (80, 24), (120, 38)] {
        let screen = d.screen(w, h);
        for label in [
            "Запущена",
            "Профиль ведущего",
            "Перезапустите Relay",
            "Остановить службу",
            "Q выход",
        ] {
            assert!(screen.contains(label), "{w}×{h}: {label}");
        }
    }
    d.press(KeyCode::Char('l'));
    d.press(KeyCode::Enter);
    let en = d.screen(54, 16);
    assert!(en.contains("Stop service") && en.contains("connections will close"));
    d.event(Event::Paste("y".into()));
    assert!(matches!(d.page, Page::Confirm(Item::Service(Action::Stop))));
    d.press(KeyCode::Char('н'));
    assert!(matches!(d.page, Page::Home));
    assert!(d.screen(40, 12).contains("48×16"));
    assert!(d.press(KeyCode::Char('q')));
}

#[test]
fn secret_requires_confirmation_expires_and_cannot_reveal_an_outdated_key() {
    let dir = Sandbox::new();
    let mut d = dir.home();
    let config = Config::load(&dir.0).unwrap();
    let code = config.profile.code();
    let key = code.split_once('#').unwrap().1;
    let visible = |d: &Dashboard<'_>| {
        d.screen(48, 16)
            .split_whitespace()
            .collect::<String>()
            .contains(key)
    };
    assert!(!visible(&d));
    d.press(KeyCode::Char('3'));
    d.press(KeyCode::Enter);
    assert!(!visible(&d));
    d.press(KeyCode::Char('y'));
    assert!(visible(&d));
    d.page = Page::Secret(Instant::now() - REVEAL);
    d.tick();
    assert!(!visible(&d));
    d.press(KeyCode::Char('3'));
    config
        .rotated()
        .unwrap()
        .save(&dir.0, Some(&config))
        .unwrap();
    d.press(KeyCode::Char('y'));
    assert!(matches!(d.page, Page::Home) && matches!(d.notice, Some((false, _))));
    assert!(!visible(&d));
}

#[test]
fn rotation_does_not_accept_paste_or_an_accidental_enter() {
    let dir = Sandbox::new();
    let mut d = dir.home();
    let config = Config::load(&dir.0).unwrap();
    d.press(KeyCode::Char('4'));
    d.event(Event::Paste("ROTATE".into()));
    d.press(KeyCode::Enter);
    assert_eq!(Config::load(&dir.0).unwrap(), config);
    for c in "ROTATE".chars() {
        d.press(KeyCode::Char(c));
    }
    d.press(KeyCode::Enter);
    let rotated = Config::load(&dir.0).unwrap();
    assert!(config.profile.key() != rotated.profile.key());
    assert_eq!(config.listen, rotated.listen);
    assert!(d.needs_restart);
}

#[test]
fn preview_preserves_the_full_long_endpoint_and_service_port_check() {
    let mut form = Form::new(None);
    let path = Path::new(service::DEFAULT_CONFIG);
    let name = format!(
        "{}.{}.{}.{}:65535",
        "a".repeat(63),
        "b".repeat(63),
        "c".repeat(63),
        "d".repeat(61)
    );
    assert!(form.public.insert(&name));
    form.advance(None, path, Language::Ru).unwrap();
    assert!(form.listen.insert("127.0.0.1:80"));
    assert!(form.advance(None, path, Language::Ru).is_err());
    form.listen = form::Field::default();
    form.advance(None, path, Language::Ru).unwrap();
    let dir = Sandbox::new();
    let mut d = Dashboard::open(&dir.0, Language::Ru, true).unwrap();
    d.page = Page::Addresses(Box::new(form));
    let preview = d.screen(48, 16).split_whitespace().collect::<String>();
    assert!(preview.contains(&name) && preview.contains("0.0.0.0:65535"));
}
