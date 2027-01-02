//! Окно на испытательном стенде: ввод, ожидание и текст на экране.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use egui::{Event, Key, Modifiers, ViewportCommand};
use ro_desktop::{App, Start};
use ro_documents::{DocumentKind, OpenDocument, OpenOptions};
use ro_i18n::Language;
use ro_stage::{Stage, click, key, press, release};

pub const COMMAND: Modifiers = Modifiers::COMMAND;

pub struct Desk {
    pub stage: Stage,
    pub app: App,
}

/// Отдельная папка теста. Прежнее содержимое удаляется.
pub fn folder(name: &str) -> PathBuf {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path).unwrap();
    path
}

pub fn options() -> OpenOptions {
    let mut options = OpenOptions::default();
    options.environment.language = Language::Russian;
    options
}

impl Desk {
    pub fn new(state: &Path, files: Vec<PathBuf>) -> Self {
        Self::sized(1280., 800.0, state, files)
    }

    /// Высокое окно: панель свойств видна в нём целиком, без прокрутки.
    pub fn tall(state: &Path, files: Vec<PathBuf>) -> Self {
        Self::sized(1280., 2400.0, state, files)
    }

    pub fn sized(width: f32, height: f32, state: &Path, files: Vec<PathBuf>) -> Self {
        let mut stage = Stage::new(width, height);
        let count = files.len();
        let start = Start {
            folder: Some(state.to_owned()),
            language: Language::Russian,
            files,
            has_system_clipboard: false,
        };
        let app = App::new(&stage.ctx, start);
        stage.frame(Vec::new(), |_| {});
        let mut desk = Self { stage, app };
        desk.wait("открытие файлов", |desk| {
            desk.app.window().tabs().len() == count
        });
        desk
    }

    pub fn send(&mut self, events: Vec<Event>) {
        for events in [events, Vec::new(), Vec::new()] {
            self.stage.frame(events, |ui| self.app.show(ui));
        }
    }

    pub fn press(&mut self, button: Key, modifiers: Modifiers) {
        self.send(key(button, modifiers));
    }

    /// Открывает или закрывает поиск команд.
    pub fn open_commands(&mut self) {
        self.press(Key::P, COMMAND | Modifiers::SHIFT);
    }

    pub fn click_on(&mut self, label: &str) {
        let found = self.stage.find(label);
        let rect = found.unwrap_or_else(|| panic!("нет «{label}»:\n{}", self.stage.text()));
        let center = rect.center();
        self.send(click(center.x, center.y));
    }

    /// Нажимает элемент по его имени для программ чтения с экрана: у кнопок со
    /// значком текста нет.
    pub fn choose(&mut self, name: &str) {
        self.click(name, |_, node| {
            node.label().is_some_and(|label| label.starts_with(name))
        });
    }

    /// Открывает список с подписью.
    pub fn open_list(&mut self, title: &str) {
        self.click(title, |tree, node| {
            let is_title = |id: &egui::accesskit::NodeId| {
                let own = tree.nodes.iter().find(|(known, _)| known == id);
                own.is_some_and(|(_, own)| own.label().or(own.value()) == Some(title))
            };
            node.role() == egui::accesskit::Role::ComboBox
                && node.labelled_by().iter().any(is_title)
        });
    }

    fn click(
        &mut self,
        name: &str,
        is_wanted: impl Fn(&egui::accesskit::TreeUpdate, &egui::accesskit::Node) -> bool,
    ) {
        self.stage.ctx.enable_accesskit();
        self.send(Vec::new());
        let tree = self.stage.accessibility().expect("нет дерева AccessKit");
        let mut nodes = tree.nodes.iter();
        let found = nodes.find(|(_, node)| {
            node.supports_action(egui::accesskit::Action::Click) && is_wanted(tree, node)
        });
        let (id, _) = found.unwrap_or_else(|| panic!("нет элемента «{name}»"));
        let event = egui::accesskit::ActionRequest {
            action: egui::accesskit::Action::Click,
            target_tree: tree.tree_id,
            target_node: *id,
            data: None,
        };
        self.send(vec![Event::AccessKitActionRequest(event)]);
    }

    /// Ставит курсор в поле с подписью.
    pub fn focus(&mut self, label: &str) {
        self.stage.ctx.enable_accesskit();
        self.send(Vec::new());
        let tree = self.stage.accessibility().expect("нет дерева AccessKit");
        let named: Vec<_> = tree
            .nodes
            .iter()
            .filter(|(_, node)| [node.label(), node.value()].contains(&Some(label)))
            .map(|(id, _)| *id)
            .collect();
        let found = tree
            .nodes
            .iter()
            .find(|(_, node)| node.labelled_by().iter().any(|id| named.contains(id)));
        // Поле без отдельной подписи называет себя само.
        let found = found.or_else(|| {
            let mut nodes = tree.nodes.iter();
            nodes.find(|(_, node)| {
                node.role() == egui::accesskit::Role::TextInput && node.label() == Some(label)
            })
        });
        let (id, _) = found.unwrap_or_else(|| panic!("нет поля «{label}»"));
        let event = egui::accesskit::ActionRequest {
            action: egui::accesskit::Action::Focus,
            target_tree: tree.tree_id,
            target_node: *id,
            data: None,
        };
        self.send(vec![Event::AccessKitActionRequest(event)]);
    }

    /// Копирует выделенное и возвращает текст буфера обмена.
    pub fn copy(&mut self, event: Event) -> String {
        self.stage.frame(vec![event], |ui| self.app.show(ui));
        self.stage.copied().expect("ничего не скопировано")
    }

    pub fn wait(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        let started = Instant::now();
        while !done(self) {
            assert!(started.elapsed() < Duration::from_secs(20), "{what}");
            std::thread::sleep(Duration::from_millis(2));
            self.send(Vec::new());
        }
        self.send(Vec::new());
    }

    /// Щелчок настоящей мышью: кнопку отпускают через несколько кадров.
    pub fn tap(&mut self, x: f32, y: f32) {
        self.send(press(x, y));
        self.send(release(x, y));
    }

    /// Просит закрыть окно, как крестик в заголовке. `true` — окно закрылось.
    pub fn close_window(&mut self) -> bool {
        self.stage.is_closing = true;
        for _ in 0..8 {
            let is_asked = self.stage.is_closing;
            self.stage.frame(Vec::new(), |ui| self.app.show(ui));
            let commands = self.stage.commands();
            if is_asked && !commands.contains(&ViewportCommand::CancelClose) {
                return true;
            }
            self.stage.is_closing = commands.contains(&ViewportCommand::Close);
        }
        false
    }

    pub fn sees(&self, text: &str) -> bool {
        self.stage.text().contains(text)
    }

    pub fn document(&self) -> &OpenDocument {
        &self.app.window().active().unwrap().document
    }

    pub fn writer_text(&self) -> String {
        let OpenDocument::Writer(opened) = self.document() else {
            panic!("активен не Writer");
        };
        opened.session.model().paragraphs()[0].text().to_owned()
    }
}

/// Файл нового документа.
pub fn file(folder: &Path, kind: DocumentKind, name: &str) -> PathBuf {
    let path = folder.join(name);
    let blank = OpenDocument::blank(kind, &options()).unwrap();
    fs::write(&path, blank.write().unwrap()).unwrap();
    path
}
