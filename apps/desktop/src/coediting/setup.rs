//! Подключение ведущего к своему серверу до подготовки документа.
use egui::{Button, Id, Key, Response, RichText, Spinner, Ui};
use ro_coediting::{RelayProfile, RelayStatus};
use ro_i18n::{Language, tr};
use ro_shell::TabId;
use ro_view_kit::Kit;

use super::dialog::Wish;
use super::lead::Door;

/// Номер нужен, чтобы результат отменённой подготовки не открыл новый сеанс.
pub(super) struct Opening {
    pub door: Door,
    pub number: u64,
    pub tries: u8,
}

pub(super) struct Setup {
    code: String,
    remember: bool,
    focus: bool,
    failure: Option<RelayStatus>,
    opening: Option<Opening>,
}

impl Setup {
    pub fn new(known: Option<String>) -> Self {
        Self {
            remember: known.is_some(),
            code: known.unwrap_or_default(),
            focus: true,
            failure: None,
            opening: None,
        }
    }

    pub fn connect(&mut self, door: Door, number: u64) {
        self.failure = None;
        self.opening = Some(Opening {
            door,
            number,
            tries: 0,
        });
    }

    /// Отказ или обрыв до готовности документа оставляет исходную вкладку
    /// и историю отмены как есть. Ведущий может исправить профиль.
    fn ready(&mut self) -> Option<&mut Opening> {
        match self.opening.as_ref()?.door.status() {
            RelayStatus::Connecting => None,
            RelayStatus::Ready => self.opening.as_mut(),
            failure => {
                self.failure = Some(failure);
                self.opening = None;
                None
            }
        }
    }

    /// Сначала сервер принимает ведущего, потом готовим документ один раз.
    pub fn prepare(&mut self) -> Option<u64> {
        let opening = self.ready()?;
        if opening.tries > 0 {
            return None;
        }
        opening.tries = 1;
        Some(opening.number)
    }

    pub fn take(&mut self, number: u64) -> Option<Opening> {
        if self.opening.as_ref()?.number != number {
            return None;
        }
        self.ready()?;
        self.opening.take()
    }

    pub fn retry(&mut self, mut opening: Opening) {
        opening.tries += 1;
        self.opening = Some(opening);
    }

    pub fn remembered(&self) -> Option<String> {
        self.remember.then(|| self.code.clone())
    }

    pub fn show(&mut self, ui: &mut Ui, kit: &Kit, tab: TabId, known: bool) -> Option<Wish> {
        let language = kit.language;
        if let Some(opening) = &self.opening {
            let text = if opening.tries == 0 {
                status(RelayStatus::Connecting, language)
            } else {
                language.pick("Готовим документ…", "Preparing the document…")
            };
            ui.horizontal(|ui| {
                ui.add(Spinner::new().size(14.0));
                ui.label(text);
            });
            return ui
                .button(language.pick("Отменить", "Cancel"))
                .clicked()
                .then_some(Wish::Close);
        }
        ui.label(language.pick(
            "Вставьте профиль от администратора или установите RustOffice Relay на свой VPS.",
            "Paste the profile from your administrator or install RustOffice Relay on your VPS.",
        ));
        ui.add_space(8.);
        let label = ui.label(language.pick(
            "Закрытый профиль RustOffice Relay",
            "Private RustOffice Relay profile",
        ));
        let field = secret(
            ui,
            &mut self.code,
            "relay-profile",
            "rustoffice-relay://…",
            label.id,
        );
        if std::mem::take(&mut self.focus) {
            field.request_focus();
        }
        if field.changed() {
            self.failure = None;
        }
        let profile = RelayProfile::read(&self.code);
        if let Some(profile) = &profile {
            endpoint(ui, profile.endpoint(), language);
        } else if !self.code.trim().is_empty() {
            let text = language.pick(
                "Вставьте весь профиль rustoffice-relay://… вместе с ключом.",
                "Paste the complete rustoffice-relay://… profile including its key.",
            );
            ui.label(RichText::new(text).color(kit.colors.warning));
        }
        if let Some(failure) = self.failure {
            ui.label(RichText::new(status(failure, language)).color(kit.colors.error));
        }
        let mut wish = None;
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(
                &mut self.remember,
                language.pick(
                    "Запомнить до закрытия окна",
                    "Remember until the window closes",
                ),
            );
            if known
                && ui
                    .button(language.pick("Забыть профиль", "Forget profile"))
                    .clicked()
            {
                *self = Self::new(None);
                wish = Some(Wish::ForgetProfile);
            } else if !self.code.is_empty()
                && ui.button(language.pick("Очистить", "Clear")).clicked()
            {
                self.code.clear();
                self.failure = None;
                field.request_focus();
            }
        });
        ui.add_space(6.);
        ui.label(language.pick(
            "Отправляйте участникам только приглашения. Держите вкладку открытой, пока вы работаете вместе.",
            "Only share invitations with participants. Keep this tab open while you work together.",
        ));
        ui.weak(language.pick(
            "После подключения список отмены начнётся заново.",
            "Undo history starts over once connected.",
        ));
        ui.add_space(12.);
        ui.horizontal_wrapped(|ui| {
            let start = Button::new(language.pick("Начать", "Start"));
            let entered = field.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
            if ui.add_enabled(profile.is_some(), start).clicked() || entered {
                wish = profile.map(|profile| Wish::Start(tab, profile));
            }
            if ui.button(language.pick("Закрыть", "Close")).clicked() {
                wish = Some(Wish::Close);
            }
            if ui
                .link(language.pick("У меня есть приглашение", "I have an invitation"))
                .clicked()
            {
                wish = Some(Wish::AskInvite);
            }
        });
        wish
    }
}

/// Отдельные поля для приглашения и профиля. Не оставляем код в отмене
/// egui, откуда его можно было бы восстановить в следующем диалоге.
pub(super) fn secret(ui: &mut Ui, value: &mut String, id: &str, hint: &str, label: Id) -> Response {
    let field = ro_view_kit::singleline(value)
        .id_salt(id)
        .password(true)
        .char_limit(4096)
        .desired_width(f32::INFINITY)
        .hint_text(hint);
    let mut output = field.show(ui);
    output.state.clear_undoer();
    output.state.store(ui.ctx(), output.response.id);
    output.response.response.labelled_by(label)
}

pub(super) fn endpoint(ui: &mut Ui, address: &str, language: Language) {
    ui.label(RichText::new(tr!(language, "Сервер · {address}", "Server · {address}")).strong());
}

pub(super) fn status(status: RelayStatus, language: Language) -> &'static str {
    match status {
        RelayStatus::Connecting => language.pick(
            "Подключаемся к RustOffice Relay…",
            "Connecting to RustOffice Relay…",
        ),
        RelayStatus::Ready => language.pick("Сервер на связи", "Server connected"),
        RelayStatus::Offline => language.pick(
            "Сервер недоступен. Проверьте адрес и подключение к сети.",
            "Cannot reach the server. Check the address and your network connection.",
        ),
        RelayStatus::Denied => language.pick(
            "Сервер отклонил профиль. Проверьте ключ у администратора.",
            "The server rejected the profile. Check the key with your administrator.",
        ),
        RelayStatus::Busy => language.pick(
            "Сервер занят. Повторите попытку позже.",
            "Server busy. Try again later.",
        ),
    }
}
