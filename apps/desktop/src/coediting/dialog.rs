//! Окно совместной работы: приглашения, участники и вход в чужой документ.

use egui::{
    Button, ComboBox, Context, Id, Key, Label, Modal, Modifiers, RichText, ScrollArea, Spinner, Ui,
};
use ro_coediting::{Invite, MAX_NAME, RelayProfile, RelayStatus, Right};
use ro_i18n::{Language, tr};
use ro_session::Lane;
use ro_shell::{TabId, Window};
use ro_view_kit::{Kit, person_color};

use super::conflicts::{self, Choice};
use super::follow::Follow;
use super::lead::Lead;
use super::setup::{self, Setup};
use super::{Coediting, Role, Stage};

const WIDTH: f32 = 520.0;

pub(super) enum Dialog {
    /// Закрытие окна отменяет незавершённое подключение.
    Start {
        tab: TabId,
        setup: Box<Setup>,
    },
    Manage {
        tab: TabId,
        copied: Option<Right>,
    },
    Join {
        code: String,
        name: String,
        focus: bool,
    },
    /// Ждём ведущего. Число — номер участия.
    Calling(u64),
}

/// Чего хочет пользователь.
pub(super) enum Wish {
    Start(TabId, RelayProfile),
    ForgetProfile,
    AskInvite,
    Finish(TabId),
    Admit(TabId, usize, Right),
    Remove(TabId, usize),
    Right(TabId, usize, Right),
    Join(Box<Invite>, String),
    Cancel(u64),
    /// Показать, где работает участник.
    Visit(TabId, Lane),
    /// Что сделать с правками, которые не сошлись.
    Resolve(TabId, Choice),
    /// Соединиться, не дожидаясь конца паузы.
    Hurry(TabId),
    Close,
}

fn name_of(right: Right, language: Language) -> &'static str {
    match right {
        Right::Read => language.pick("Читает", "Reads"),
        Right::Edit => language.pick("Правит", "Edits"),
    }
}

pub(super) fn stage(stage: Stage, language: Language) -> String {
    let text = match stage {
        Stage::Calling(Some(pause)) => {
            return tr!(
                language,
                "Нет связи с ведущим, следующая попытка через {pause} с",
                "No connection to the host, next attempt in {pause} s"
            );
        }
        Stage::Calling(None) => language.pick("Соединяемся с ведущим", "Connecting to the host"),
        Stage::Waiting => language.pick("Ждём, пока ведущий впустит", "Waiting for the host"),
        Stage::Opening => language.pick("Открываем документ", "Opening the document"),
        Stage::Live => language.pick("На связи", "Connected"),
    };
    text.to_owned()
}

fn weak(ui: &mut Ui, kit: &Kit, text: &str) {
    ui.label(RichText::new(text).color(kit.colors.weak));
}

impl Dialog {
    pub fn start(tab: TabId, known: Option<String>) -> Self {
        Self::Start {
            tab,
            setup: Box::new(Setup::new(known)),
        }
    }

    pub fn join(name: String) -> Self {
        Self::Join {
            code: String::new(),
            name,
            focus: true,
        }
    }

    /// `None` — окно остаётся открытым.
    pub fn show(
        &mut self,
        ctx: &Context,
        kit: &Kit,
        all: &Coediting,
        window: &Window,
    ) -> Option<Wish> {
        let language = kit.language;
        let mut wish = None;
        let frame = egui::Frame::popup(&ctx.global_style()).inner_margin(18.0);
        let modal = Modal::new(Id::unique("coediting")).frame(frame);
        let shown = modal.show(ctx, |ui| {
            ui.set_width(WIDTH.min(ctx.content_rect().width() - 60.0));
            let title = language.pick("Совместная работа", "Co-editing");
            ui.label(RichText::new(title).size(17.0).strong());
            ui.add_space(8.0);
            wish = match self {
                Self::Start { tab, setup } => setup.show(ui, kit, *tab, all.remembered.is_some()),
                Self::Manage { tab, copied } => match all.roles.get(tab) {
                    Some(Role::Lead(lead)) => manage(ui, kit, *tab, lead, copied),
                    Some(Role::Follow(follow)) => follows(ui, kit, *tab, follow),
                    None => Some(Wish::Close),
                },
                Self::Join { code, name, focus } => join(ui, kit, code, name, focus),
                Self::Calling(number) => {
                    let mut calling = all.calling.iter();
                    match calling.find(|own| own.number == *number) {
                        Some(follow) => waits(ui, language, follow),
                        None => Some(Wish::Close),
                    }
                }
            };
        });
        if let Self::Start { tab, .. } | Self::Manage { tab, .. } = self
            && window.tab(*tab).is_none()
        {
            return Some(Wish::Close);
        }
        let escape = ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape));
        if wish.is_none() && (escape || shown.should_close()) {
            wish = Some(Wish::Close);
        }
        wish
    }
}

fn manage(
    ui: &mut Ui,
    kit: &Kit,
    tab: TabId,
    lead: &Lead,
    copied: &mut Option<Right>,
) -> Option<Wish> {
    let language = kit.language;
    let mut wish = None;
    setup::endpoint(ui, lead.endpoint(), language);
    let status = lead.status();
    let message = setup::status(status, language);
    let ready = status == RelayStatus::Ready;
    if ready {
        ui.label(message);
    } else {
        ui.label(RichText::new(message).color(kit.colors.warning));
        let hint = if status == RelayStatus::Denied {
            language.pick(
                "Завершите сеанс и начните новый с действующим профилем.",
                "End this session and start a new one with a valid profile.",
            )
        } else {
            language.pick(
                "RustOffice восстанавливает связь. Для смены профиля завершите сеанс и начните новый.",
                "RustOffice is reconnecting. To change the profile, end this session and start a new one.",
            )
        };
        weak(ui, kit, hint);
    }
    ui.add_space(6.0);
    ui.label(language.pick(
        "Скопируйте приглашение и отправьте его лично. Участнику достаточно вставить его в «Войти по приглашению» и дождаться вашего разрешения.",
        "Copy an invitation and send it privately. Participants paste it into “Join with an invitation” and wait for your approval.",
    ));
    ui.horizontal_wrapped(|ui| {
        let read = language.pick("Приглашение читать", "Invitation to read");
        let edit = language.pick("Приглашение править", "Invitation to edit");
        for (right, title) in [(Right::Read, read), (Right::Edit, edit)] {
            if ui.add_enabled(ready, Button::new(title)).clicked()
                && let Some(code) = lead.code(right)
            {
                ui.ctx().copy_text(code);
                *copied = Some(right);
            }
        }
    });
    if let Some(right) = copied {
        let confirmation = match right {
            Right::Read => language.pick(
                "Скопировано приглашение на чтение.",
                "Read-only invitation copied.",
            ),
            Right::Edit => language.pick(
                "Скопировано приглашение на правку.",
                "Editing invitation copied.",
            ),
        };
        ui.label(confirmation);
    }
    ui.separator();
    if lead.people.is_empty() {
        weak(
            ui,
            kit,
            language.pick("Участников пока нет.", "No participants yet."),
        );
    }
    let area = ScrollArea::vertical().max_height(260.0);
    area.auto_shrink([false, true]).show(ui, |ui| {
        for index in 0..lead.people.len() {
            ui.push_id(index, |ui| {
                if let Some(own) = person(ui, kit, tab, lead, index) {
                    wish = Some(own);
                }
            });
        }
    });
    if let Some(choice) = conflicts::show(ui, kit, &lead.conflicts) {
        wish = Some(Wish::Resolve(tab, choice));
    }
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        let title = language.pick("Закончить для всех", "End for everyone");
        if ui.button(title).clicked() {
            wish = Some(Wish::Finish(tab));
        }
        if ui
            .button(language.pick("Закрыть окно", "Close window"))
            .clicked()
        {
            wish = Some(Wish::Close);
        }
    });
    wish
}

fn person(ui: &mut Ui, kit: &Kit, tab: TabId, lead: &Lead, index: usize) -> Option<Wish> {
    let language = kit.language;
    let own = &lead.people[index];
    let mut wish = None;
    ui.horizontal_wrapped(|ui| {
        if own.is_admitted {
            dot(ui, own.lane);
        }
        ui.add_sized(
            [150.0, 20.0],
            Label::new(RichText::new(&own.name).strong()).truncate(),
        )
        .on_hover_text(&own.name);
        if !own.is_admitted {
            // Право просит приглашение, но решает ведущий.
            if own.right == Right::Edit
                && ui
                    .button(language.pick("Впустить править", "Let edit"))
                    .clicked()
            {
                wish = Some(Wish::Admit(tab, index, Right::Edit));
            }
            if ui
                .button(language.pick("Впустить читать", "Let read"))
                .clicked()
            {
                wish = Some(Wish::Admit(tab, index, Right::Read));
            }
            if ui.button(language.pick("Отказать", "Decline")).clicked() {
                wish = Some(Wish::Remove(tab, index));
            }
            return;
        }
        let combo = ComboBox::from_id_salt("right").selected_text(name_of(own.right, language));
        combo.show_ui(ui, |ui| {
            for right in [Right::Read, Right::Edit] {
                let title = name_of(right, language);
                let shown = ui.selectable_label(own.right == right, title);
                if shown.clicked() && own.right != right {
                    wish = Some(Wish::Right(tab, index, right));
                }
            }
        });
        if ui.button(language.pick("Отключить", "Remove")).clicked() {
            wish = Some(Wish::Remove(tab, index));
        }
        match own.is_online() {
            true => {
                if visit(ui, language) {
                    wish = Some(Wish::Visit(tab, own.lane));
                }
            }
            false => weak(ui, kit, language.pick("нет связи", "offline")),
        }
    });
    wish
}

/// Цвет, которым участник отмечен в документе.
fn dot(ui: &mut Ui, lane: Lane) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
    ui.painter()
        .circle_filled(rect.center(), 4.5, person_color(lane));
}

fn visit(ui: &mut Ui, language: Language) -> bool {
    let title = language.pick("Показать место", "Show place");
    let hint = language.pick(
        "Переносит ваш курсор туда, где работает участник",
        "Moves your cursor to where the participant is working",
    );
    ui.button(title).on_hover_text(hint).clicked()
}

fn follows(ui: &mut Ui, kit: &Kit, tab: TabId, follow: &Follow) -> Option<Wish> {
    let language = kit.language;
    ui.label(stage(follow.stage, language));
    ui.label(match follow.right {
        Right::Read => language.pick(
            "Документ открыт вам только для чтения.",
            "You can only read the document.",
        ),
        Right::Edit => language.pick(
            "Вы можете править документ. Файл хранится у ведущего, свою копию сохраните командой «Сохранить как».",
            "You can edit the document. The host keeps the file; use “Save as” to keep a copy.",
        ),
    });
    let mut wish = None;
    if matches!(follow.stage, Stage::Calling(_)) && follow.right == Right::Edit {
        weak(
            ui,
            kit,
            language.pick(
                "Правьте дальше: программа отправит правки, когда связь вернётся. Вкладку до этого не закрывайте.",
                "Keep editing: the program sends your edits when the connection is back. Do not close the tab until then.",
            ),
        );
    }
    ui.separator();
    for (lane, name) in follow.roster.here().filter(|own| own.0 != follow.lane()) {
        ui.push_id(lane.number(), |ui| {
            ui.horizontal_wrapped(|ui| {
                dot(ui, lane);
                let name = match lane == Lane::HOST {
                    true => tr!(language, "{name} (ведущий)", "{name} (host)"),
                    false => name.to_owned(),
                };
                ui.label(name);
                if visit(ui, language) {
                    wish = Some(Wish::Visit(tab, lane));
                }
            });
        });
    }
    if let Some(choice) = conflicts::show(ui, kit, &follow.conflicts) {
        wish = Some(Wish::Resolve(tab, choice));
    }
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        if matches!(follow.stage, Stage::Calling(_))
            && ui
                .button(language.pick("Повторить сейчас", "Try now"))
                .clicked()
        {
            wish = Some(Wish::Hurry(tab));
        }
        if ui.button(language.pick("Выйти", "Leave")).clicked() {
            wish = Some(Wish::Finish(tab));
        }
        if ui
            .button(language.pick("Закрыть окно", "Close window"))
            .clicked()
        {
            wish = Some(Wish::Close);
        }
    });
    wish
}

fn join(
    ui: &mut Ui,
    kit: &Kit,
    code: &mut String,
    name: &mut String,
    focus: &mut bool,
) -> Option<Wish> {
    let language = kit.language;
    let label = ui.label(language.pick("Приглашение от ведущего", "Invitation from the host"));
    let field = setup::secret(ui, code, "join-code", "rustoffice-join://…", label.id);
    if std::mem::take(focus) {
        field.request_focus();
    }
    let invite = Invite::read(code);
    if let Some(invite) = &invite {
        setup::endpoint(ui, invite.endpoint(), language);
    } else if !code.trim().is_empty() {
        let text = if code.trim().starts_with("rustoffice-relay://") {
            language.pick(
                "Это закрытый профиль ведущего. Попросите приглашение и не передавайте этот профиль.",
                "This is a private host profile. Ask for an invitation and keep this profile private.",
            )
        } else {
            language.pick(
                "Вставьте приглашение rustoffice-join://… целиком или попросите новое.",
                "Paste the complete rustoffice-join://… invitation or ask for a new one.",
            )
        };
        ui.label(RichText::new(text).color(kit.colors.warning));
    }
    ui.add_space(6.0);
    let label = ui.label(language.pick("Как вас назвать", "Your name"));
    let field = ro_view_kit::singleline(name)
        .char_limit(MAX_NAME)
        .desired_width(260.0);
    ui.add(field).labelled_by(label.id);
    weak(
        ui,
        kit,
        language.pick(
            "Проверьте адрес сервера перед входом. Сервер увидит ваш IP-адрес, ведущий увидит имя. Профиль сервера вам не нужен.",
            "Check the server address before joining. The server sees your IP address and the host sees your name. You do not need a server profile.",
        ),
    );
    ui.add_space(12.0);
    let mut wish = None;
    ui.horizontal(|ui| {
        let is_ready = invite.is_some() && !name.trim().is_empty();
        let button = Button::new(language.pick("Попроситься", "Ask to join"));
        if ui.add_enabled(is_ready, button).clicked() {
            wish = invite.map(|own| Wish::Join(Box::new(own), name.trim().to_owned()));
        }
        if ui.button(language.pick("Закрыть", "Close")).clicked() {
            wish = Some(Wish::Close);
        }
    });
    wish
}

fn waits(ui: &mut Ui, language: Language, follow: &Follow) -> Option<Wish> {
    ui.horizontal(|ui| {
        ui.add(Spinner::new().size(14.0));
        ui.label(stage(follow.stage, language));
    });
    if matches!(follow.stage, Stage::Calling(Some(_))) {
        ui.label(language.pick(
            "Проверьте связь с сервером RustOffice Relay и уточните у ведущего, действует ли приглашение.",
            "Check your connection to RustOffice Relay and ask the host if the invitation is still valid.",
        ));
    }
    ui.add_space(12.0);
    let mut wish = None;
    ui.horizontal(|ui| {
        if ui.button(language.pick("Отменить", "Cancel")).clicked() {
            wish = Some(Wish::Cancel(follow.number));
        }
        if ui.button(language.pick("Свернуть", "Hide")).clicked() {
            wish = Some(Wish::Close);
        }
    });
    wish
}
