//! Подключение модели: служба на этом компьютере или внешняя.

use std::sync::Arc;

use egui::{ComboBox, RichText, TextEdit, Ui};
use ro_ai_context::{Provider, ProviderError};
use ro_ai_local::{Found, LocalService};
use ro_ai_remote::{ExternalService, Key, Protocol};
use ro_i18n::{Language, Localize, tr};
use ro_view_kit::Kit;
use serde::{Deserialize, Serialize};

use super::Step;
use crate::dialogs::sentence;
use crate::request::Request;

/// Подключение между запусками. Ключ сюда не входит.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Connection {
    /// Внешняя служба. Иначе служба на этом компьютере.
    pub is_external: bool,
    #[serde(default)]
    pub protocol: String,
    pub address: String,
    pub model: String,
}

impl Connection {
    pub(super) fn provider(&self, key: &Key) -> Result<Arc<dyn Provider>, ProviderError> {
        if self.is_external {
            let protocol = Protocol::from_id(&self.protocol).unwrap_or_default();
            let service = ExternalService::new(protocol, &self.address, &self.model, key)?;
            return Ok(Arc::new(service));
        }
        Ok(Arc::new(LocalService::new(&self.address, &self.model)?))
    }
}

/// Поля формы до подключения.
pub(super) struct Form {
    is_open: bool,
    /// Поля заполнены из настроек.
    is_filled: bool,
    is_external: bool,
    protocol: Protocol,
    address: String,
    model: String,
    /// Ключ живёт до закрытия окна.
    pub key: Key,
    typed_key: String,
    is_searching: bool,
    /// Адрес и модель, с которыми начали поиск.
    asked: (String, String),
    found: Option<Vec<Found>>,
}

impl Default for Form {
    fn default() -> Self {
        Self {
            is_open: false,
            is_filled: false,
            is_external: false,
            protocol: Protocol::default(),
            address: String::new(),
            model: String::new(),
            key: Key::from_environment(),
            typed_key: String::new(),
            is_searching: false,
            asked: Default::default(),
            found: None,
        }
    }
}

impl Form {
    pub fn is_needed(&self, connection: Option<&Connection>) -> bool {
        self.is_open || connection.is_none()
    }

    pub fn close(&mut self) {
        self.is_open = false;
        self.is_filled = false;
        self.found = None;
        self.typed_key.clear();
    }

    /// Кнопка, которая возвращает форму.
    pub fn change(&mut self, ui: &mut Ui, language: Language) {
        if ui.button(language.pick("Изменить", "Change")).clicked() {
            self.is_open = true;
        }
    }

    pub fn start_search(&mut self) {
        self.is_searching = true;
        self.asked = (self.address.clone(), self.model.clone());
    }

    pub fn stop_search(&mut self) {
        self.is_searching = false;
    }

    /// Единственную найденную модель выбирать незачем. Адрес, набранный за время
    /// поиска, остаётся.
    pub fn receive(&mut self, found: Vec<Found>) {
        let is_untouched = (&self.address, &self.model) == (&self.asked.0, &self.asked.1);
        let mut models = found
            .iter()
            .flat_map(|service| service.models.iter().map(move |model| (service, model)));
        if let (Some((service, model)), None) = (models.next(), models.next())
            && is_untouched
        {
            self.address.clone_from(&service.address);
            self.model.clone_from(model);
        }
        self.is_searching = false;
        self.found = Some(found);
    }

    fn fill(&mut self, connection: Option<&Connection>) {
        if std::mem::replace(&mut self.is_filled, true) {
            return;
        }
        if let Some(known) = connection {
            self.is_external = known.is_external;
            self.protocol = Protocol::from_id(&known.protocol).unwrap_or_default();
            self.address.clone_from(&known.address);
            self.model.clone_from(&known.model);
        }
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        kit: &Kit,
        connection: Option<&Connection>,
        output: &mut Vec<Request>,
    ) {
        let language = kit.language;
        self.fill(connection);
        let note = |ui: &mut Ui, text: &str| {
            ui.add(egui::Label::new(RichText::new(text).weak()).wrap());
        };
        note(
            ui,
            language.pick(
                "Помощник отвечает о выделенном фрагменте и предлагает правки. Сначала выберите, какая модель будет отвечать.",
                "The assistant answers about the selected fragment and suggests changes. First choose the model that will answer.",
            ),
        );
        ui.add_space(6.0);
        let was_external = self.is_external;
        ui.radio_value(
            &mut self.is_external,
            false,
            language.pick("Модель на этом компьютере", "Model on this computer"),
        );
        ui.radio_value(
            &mut self.is_external,
            true,
            language.pick("Внешняя служба", "External service"),
        );
        if was_external != self.is_external {
            // Адрес и модель другой службы здесь не подойдут.
            self.address.clear();
            self.model.clear();
        }
        ui.add_space(6.0);
        match self.is_external {
            true => {
                note(
                    ui,
                    language.pick(
                        "Выделенный текст и ваше задание будут уходить на этот адрес. Каждую отправку вы подтверждаете кнопкой.",
                        "The selected text and your instruction will be sent to this address. You confirm every request with a button.",
                    ),
                );
                self.external(ui, language);
            }
            false => self.local(ui, language, output),
        }
        ui.add_space(8.0);
        self.finish(ui, kit, connection, output);
    }

    fn local(&mut self, ui: &mut Ui, language: Language, output: &mut Vec<Request>) {
        let search = egui::Button::new(language.pick("Найти модели", "Find models"));
        let search = ui.add_enabled(!self.is_searching, search);
        let search = search.on_hover_text(language.pick(
            "Проверить обычные адреса Ollama, LM Studio и llama.cpp",
            "Check the usual addresses of Ollama, LM Studio and llama.cpp",
        ));
        if search.clicked() {
            output.push(Step::Discover.into());
        }
        if let Some(found) = &self.found {
            if found.iter().all(|service| service.models.is_empty()) {
                let text = language.pick(
                    "Работающих служб не нашлось. Запустите Ollama, LM Studio или llama.cpp либо укажите адрес.",
                    "No running services were found. Start Ollama, LM Studio or llama.cpp, or enter an address.",
                );
                ui.add(egui::Label::new(text).wrap());
            }
            for service in found {
                for model in &service.models {
                    let is_on = self.address == service.address && self.model == *model;
                    let name = format!("{model} · {}", service.name);
                    if ui.selectable_label(is_on, name).clicked() {
                        self.address.clone_from(&service.address);
                        self.model.clone_from(model);
                    }
                }
            }
        }
        let address = language.pick("Адрес службы", "Service address");
        field(ui, address, "http://127.0.0.1:11434", &mut self.address);
        field(ui, language.pick("Модель", "Model"), "", &mut self.model);
    }

    fn external(&mut self, ui: &mut Ui, language: Language) {
        ui.add_space(6.0);
        ui.label(language.pick("Протокол", "Protocol"));
        ComboBox::from_id_salt("assistant protocol")
            .selected_text(self.protocol.title().get(language))
            .show_ui(ui, |ui| {
                for known in Protocol::ALL {
                    ui.selectable_value(&mut self.protocol, known, known.title().get(language));
                }
            });
        let (address, model) = match self.protocol {
            Protocol::Completions => ("https://", ""),
            Protocol::Messages => ("https://api.anthropic.com", "claude-opus-5-5"),
        };
        let title = language.pick("Адрес службы", "Service address");
        field(ui, title, address, &mut self.address);
        field(ui, language.pick("Модель", "Model"), model, &mut self.model);
        let hint = match self.key.is_empty() {
            true => "",
            false => language.pick("ключ уже введён", "the key is already entered"),
        };
        let key = ro_view_kit::singleline(&mut self.typed_key)
            .password(true)
            .hint_text(hint);
        labelled(ui, language.pick("Ключ доступа", "Access key"), key);
        let variable = Key::VARIABLE;
        let text = tr!(
            language,
            "Ключ хранится только до закрытия окна. Его можно передать и через переменную среды {variable}.",
            "The key is kept only until the window closes. It can also be passed in the environment variable {variable}."
        );
        ui.add(egui::Label::new(RichText::new(text).weak()).wrap());
    }

    fn finish(
        &mut self,
        ui: &mut Ui,
        kit: &Kit,
        connection: Option<&Connection>,
        output: &mut Vec<Request>,
    ) {
        let language = kit.language;
        let wanted = Connection {
            is_external: self.is_external,
            protocol: match self.is_external {
                true => self.protocol.id().to_owned(),
                false => String::new(),
            },
            address: self.address.trim().to_owned(),
            model: self.model.trim().to_owned(),
        };
        let key = match self.typed_key.trim() {
            "" => self.key.clone(),
            typed => Key::new(typed),
        };
        let problem = wanted.provider(&key).err();
        ui.horizontal_wrapped(|ui| {
            let connect = egui::Button::new(language.pick("Подключить", "Connect"));
            if ui.add_enabled(problem.is_none(), connect).clicked() {
                self.key = key;
                output.push(Step::Connect(Some(wanted)).into());
            }
            if connection.is_some() {
                let off = language.pick("Отключить", "Disconnect");
                if ui.button(off).clicked() {
                    output.push(Step::Connect(None).into());
                }
                if ui.button(language.pick("Отмена", "Cancel")).clicked() {
                    self.close();
                }
            }
        });
        // Пустая форма ещё не ошибка.
        if let Some(problem) = problem
            && !self.address.trim().is_empty()
        {
            let text = sentence(&problem.localize(language));
            ui.add(egui::Label::new(RichText::new(text).weak()).wrap());
        }
    }
}

/// Кому уходят запросы. Виден всегда, пока служба подключена.
pub(super) fn summary(ui: &mut Ui, kit: &Kit, connection: &Connection) {
    let language = kit.language;
    let (place, color) = match connection.is_external {
        true => (
            language.pick("внешняя служба", "external service"),
            kit.colors.warning,
        ),
        false => (
            language.pick("на этом компьютере", "on this computer"),
            kit.colors.weak,
        ),
    };
    let text = RichText::new(format!("{}, {place}", connection.model)).color(color);
    ui.add(egui::Label::new(text).wrap());
}

fn field(ui: &mut Ui, title: &str, hint: &str, text: &mut String) {
    labelled(ui, title, ro_view_kit::singleline(text).hint_text(hint));
}

/// Поле с названием сверху. Щелчок по названию ставит курсор в поле.
fn labelled(ui: &mut Ui, title: &str, field: TextEdit<'_>) {
    ui.add_space(2.0);
    let label = ui.add(egui::Label::new(title).sense(egui::Sense::click()));
    let field = field.align(egui::Align2::LEFT_CENTER);
    let field = ui.add(field.desired_width(f32::INFINITY));
    if label.clicked() {
        field.request_focus();
    }
    field.labelled_by(label.id);
}
