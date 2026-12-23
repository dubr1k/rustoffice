//! Помощник в окне. Отвечает тестовая служба на этом компьютере.

use std::fs;
use std::path::Path;
use std::sync::Mutex;
use std::sync::mpsc::{Sender, channel};

use egui::{Key, Modifiers};
use ro_documents::{DocumentKind, OpenDocument};
use ro_fake_service::{Answer, FakeService, completion};
use ro_stage::text;
use serde_json::{Value, json};

use crate::desk::{COMMAND, Desk, file, folder};

/// Настройки с подключённой службой.
fn connect(folder: &Path, address: &str, is_external: bool) {
    let assistant = json!({"is_external": is_external, "address": address, "model": "проба"});
    let settings = json!({"assistant": assistant});
    fs::write(folder.join("settings.json"), settings.to_string()).unwrap();
}

fn open_panel(desk: &mut Desk) {
    desk.open_commands();
    desk.send(text("помощник"));
    desk.press(Key::Enter, Modifiers::NONE);
}

/// Служба отвечает, когда тест разрешит.
fn held(reply: impl Fn(&Value) -> Value + Send + Sync + 'static) -> (FakeService, Sender<()>) {
    let (allow, wait) = channel();
    let wait = Mutex::new(wait);
    let service = FakeService::start(move |request| {
        let _ = wait.lock().unwrap().recv();
        completion(&reply(&request.body).to_string())
    });
    (service, allow)
}

/// Заменяет первый адрес запроса новым текстом.
fn replace_first(body: &Value, text: &str) -> Value {
    let user = body["messages"][1]["content"].as_str().unwrap();
    let start = user.find("<fragment>\n[").unwrap() + "<fragment>\n[".len();
    let at = user[start..].split(']').next().unwrap();
    json!({"answer": "Сделано короче", "edits": [{"op": "set_text", "at": at, "text": text}]})
}

#[test]
fn service_is_connected_by_the_user() {
    let folder = folder("assistant-form");
    let service = FakeService::start(|_| completion("{}"));
    let mut desk = Desk::new(&folder, Vec::new());
    desk.press(Key::N, COMMAND);
    open_panel(&mut desk);
    assert!(desk.sees("Сначала выберите, какая модель будет отвечать"));
    assert!(!desk.sees("Спросить"));
    // Чужой адрес как локальный не принимается.
    desk.click_on("http://127.0.0.1:11434");
    desk.send(text("http://example.com"));
    assert!(desk.sees("такую службу подключают как внешнюю"));
    desk.press(Key::A, COMMAND);
    desk.send(text(service.address()));
    desk.click_on("Модель");
    desk.send(text("проба"));
    desk.click_on("Подключить");
    assert!(desk.sees("проба, на этом компьютере"));
    let settings = folder.join("settings.json");
    desk.wait("настройки", |_| {
        fs::read_to_string(&settings).is_ok_and(|text| text.contains(service.address()))
    });
    // Подключение и просмотр фрагмента ничего не отправляют.
    assert!(service.received().is_empty());
}

#[test]
fn suggestion_is_refused_accepted_and_undone() {
    let folder = folder("assistant-review");
    let service = FakeService::start(|request| {
        completion(&replace_first(&request.body, "Короткий текст").to_string())
    });
    connect(&folder, service.address(), false);
    let mut desk = Desk::new(&folder, Vec::new());
    desk.press(Key::N, COMMAND);
    desk.send(text("Длинный и скучный текст"));
    open_panel(&mut desk);
    for round in 0..2 {
        desk.click_on("Сократить");
        desk.click_on("Спросить");
        desk.wait("ответ", |desk| desk.sees("Сделано короче"));
        assert!(desk.sees("Изменить абзац"));
        assert!(desk.sees("До правки\nДлинный и скучный текст"));
        assert!(desk.sees("После правки\nКороткий текст"));
        // До решения пользователя документ прежний.
        assert_eq!(desk.writer_text(), "Длинный и скучный текст");
        if round == 0 {
            desk.click_on("Отклонить");
            assert_eq!(desk.writer_text(), "Длинный и скучный текст");
        }
    }
    desk.click_on("Применить");
    assert_eq!(desk.writer_text(), "Короткий текст");
    assert!(desk.sees("Применено правок: 1"));
    desk.press(Key::Z, COMMAND);
    assert_eq!(desk.writer_text(), "Длинный и скучный текст");
    assert_eq!(service.received().len(), 2);
}

#[test]
fn slide_review_counts_the_words_in_the_proposal() {
    let folder = folder("assistant-slide-words");
    let service = FakeService::start(|_| {
        let reply = json!({"answer":"Пять слов", "edits":[{
            "op":"set_text", "at":"s256/o2", "text":"Итоги продаж бумаги и ручек за март"
        }]});
        completion(&reply.to_string())
    });
    connect(&folder, service.address(), false);
    let path = folder.join("deck.pptx");
    let (_, deck) = ro_fixtures::report(ro_i18n::Language::Russian)
        .into_iter()
        .find(|(name, _)| *name == "deck.pptx")
        .unwrap();
    fs::write(&path, deck).unwrap();
    let mut desk = Desk::new(&folder, vec![path]);
    open_panel(&mut desk);
    desk.click_on("Короче заголовок");
    desk.click_on("Спросить");
    desk.wait("ответ о заголовке", |desk| {
        desk.sees("Пять слов")
    });
    assert!(desk.sees("Текст на слайде · 7 слов"));
    desk.click_on("Отклонить");
    assert!(!desk.sees("Текст на слайде · 7 слов"));
}

#[test]
fn answer_returns_to_its_own_tab() {
    let folder = folder("assistant-tabs");
    let files = vec![
        file(&folder, DocumentKind::Markdown, "one.md"),
        file(&folder, DocumentKind::Markdown, "two.md"),
    ];
    let (service, allow) = held(|body| replace_first(body, "ответ"));
    let state = folder.join("state");
    fs::create_dir_all(&state).unwrap();
    connect(&state, service.address(), false);
    let mut desk = Desk::new(&state, files);
    desk.send(text("вопрос"));
    desk.press(Key::Tab, COMMAND);
    desk.send(text("соседний секрет"));
    desk.press(Key::Tab, COMMAND);
    open_panel(&mut desk);
    desk.click_on("Исправить ошибки");
    desk.click_on("Спросить");
    assert!(desk.sees("Модель отвечает"));
    // Пока модель думает, в соседней вкладке работают дальше.
    desk.press(Key::Tab, COMMAND);
    desk.send(text("!"));
    allow.send(()).unwrap();
    desk.wait("ответ", |desk| {
        desk.sees("Помощник ответил в «two.md».")
    });
    assert!(!desk.sees("Изменить, строка"));
    assert_eq!(markdown(&desk), "соседний секрет!");
    desk.press(Key::Tab, COMMAND);
    assert!(desk.sees("Изменить, строка 1"));
    // Получатель не видел соседней вкладки.
    let sent = service.received()[0].body.to_string();
    assert!(sent.contains("вопрос") && !sent.contains("секрет"));

    // Документ изменился: прежний ответ применить нельзя.
    desk.press(Key::End, COMMAND);
    desk.click_on("вопрос");
    desk.send(text("?"));
    assert!(desk.sees("Документ изменился с момента запроса"));
    assert!(desk.sees("До правки\nвопрос"));
    assert!(!desk.sees("Применить"));
    desk.click_on("Проверить заново");
    assert!(desk.sees("Выделенный фрагмент изменился, повторите запрос."));
}

fn markdown(desk: &Desk) -> String {
    let OpenDocument::Markdown(opened) = desk.document() else {
        panic!("активен не Markdown");
    };
    opened.session.model().text().to_owned()
}

#[test]
fn waiting_is_stopped_by_the_button_and_by_closing() {
    let folder = folder("assistant-stop");
    let service = FakeService::start(|_| Answer::Silent);
    connect(&folder, service.address(), false);
    let mut desk = Desk::new(&folder, Vec::new());
    desk.press(Key::N, COMMAND);
    desk.send(text("текст"));
    open_panel(&mut desk);
    desk.click_on("Сократить");
    for closed in 1..=2 {
        desk.click_on("Спросить");
        desk.wait("запрос", |_| service.received().len() == closed);
        if closed == 1 {
            // Документ остаётся доступным для правки.
            desk.click_on("Остановить");
            assert!(desk.sees("Спросить"));
            desk.send(text("!"));
            assert_eq!(desk.writer_text(), "текст!");
        } else {
            desk.press(Key::W, COMMAND);
            desk.click_on("Не сохранять");
        }
        desk.wait("закрытие соединения", |_| {
            service.abandoned() == closed
        });
    }
    assert!(desk.app.window().tabs().is_empty());
}

#[test]
fn external_service_needs_a_key_and_a_named_button() {
    let folder = folder("assistant-external");
    let service = FakeService::start(|request| {
        completion(&replace_first(&request.body, "Кратко").to_string())
    });
    connect(&folder, service.address(), true);
    let host = service.address().trim_start_matches("http://").to_owned();
    let mut desk = Desk::new(&folder, Vec::new());
    desk.press(Key::N, COMMAND);
    desk.send(text("Открытый текст"));
    open_panel(&mut desk);
    assert!(desk.sees("проба, внешняя служба"));
    desk.click_on("Сократить");
    // Без ключа запрос не уходит.
    desk.click_on(&format!("Отправить на {host}"));
    assert!(desk.sees("Внешней службе нужен ключ доступа."));
    assert!(service.received().is_empty());
    desk.click_on("Изменить");
    desk.click_on("Ключ доступа");
    desk.send(text("hidden-key"));
    assert!(!desk.sees("hidden-key"));
    desk.click_on("Подключить");
    desk.click_on(&format!("Отправить на {host}"));
    desk.wait("ответ", |desk| desk.sees("Сделано короче"));
    let request = &service.received()[0];
    assert_eq!(request.header("authorization"), Some("Bearer hidden-key"));
    // Настройки записаны, и ключа в них нет.
    desk.press(Key::Num1, COMMAND);
    let settings = folder.join("settings.json");
    desk.wait("настройки", |_| {
        fs::read_to_string(&settings).is_ok_and(|text| text.contains("\"outline\": false"))
    });
    let settings = fs::read_to_string(folder.join("settings.json")).unwrap();
    assert!(!settings.contains("hidden-key"));
}
