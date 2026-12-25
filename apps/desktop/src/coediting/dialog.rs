//! Окно совместной работы: приглашения, участники и вход в чужой документ.

use std::net::Ipv4Addr;

use egui::{
    Button, ComboBox, Context, Grid, Id, Key, Label, Modal, Modifiers, RichText, ScrollArea,
    Spinner, TextEdit, Ui,
};
use ro_coediting::{Invite, MAX_NAME, Right, own_address};
use ro_i18n::{Language, tr};
use ro_session::Lane;
use ro_shell::{TabId, Window};
use ro_view_kit::{Kit, person_color};

use super::conflicts::{self, Choice};
use super::follow::Follow;
use super::lead::Lead;
use super::{Coediting, Role, Stage};

const WIDTH: f32 = 520.0;

pub(super) enum Dialog {
    /// Адрес и порт до начала работы.
    Start {
        tab: TabId,
        network: bool,
        address: String,
        port: String,
    },
    Manage(TabId),
    Join {
        code: String,
        name: String,
    },
    /// Ждём ведущего. Число — номер участия.
    Calling(u64),
}

/// Чего хочет пользователь.
pub(super) enum Wish {
    Start(TabId, Ipv4Addr, u16),
    Finish(TabId),
    Admit(TabId, usize, Right),
    Remove(TabId, usize),
    Right(TabId, usize, Right),
    Address(TabId, String),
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
    pub fn start(tab: TabId) -> Self {
        Self::Start {
            tab,
            network: false,
            address: String::new(),
            port: String::new(),
        }
    }

    pub fn join(name: String) -> Self {
        Self::Join {
            code: String::new(),
            name,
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
                Self::Start {
                    tab,
                    network,
                    address,
                    port,
                } => {
                    let is_busy = all.opening.contains_key(tab);
                    start(ui, kit, (*tab, network, address, port), is_busy)
                }
                Self::Manage(tab) => match all.roles.get(tab) {
                    Some(Role::Lead(lead)) => manage(ui, kit, *tab, lead),
                    Some(Role::Follow(follow)) => follows(ui, kit, *tab, follow),
                    None => Some(Wish::Close),
                },
                Self::Join { code, name } => join(ui, kit, code, name),
                Self::Calling(number) => {
                    let mut calling = all.calling.iter();
                    match calling.find(|own| own.number == *number) {
                        Some(follow) => waits(ui, language, follow),
                        None => Some(Wish::Close),
                    }
                }
            };
        });
        if let Self::Start { tab, .. } | Self::Manage(tab) = self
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

fn bind_address(network: bool, address: &str) -> Option<Ipv4Addr> {
    if !network {
        return Some(Ipv4Addr::LOCALHOST);
    }
    let ip = address.trim().parse::<Ipv4Addr>().ok()?;
    (!ip.is_unspecified() && !ip.is_multicast() && !ip.is_broadcast() && !ip.is_loopback())
        .then_some(ip)
}

fn start(
    ui: &mut Ui,
    kit: &Kit,
    (tab, network, address, port): (TabId, &mut bool, &mut String, &mut String),
    is_busy: bool,
) -> Option<Wish> {
    let language = kit.language;
    ui.label(language.pick(
        "Участники соединятся прямо с этим компьютером: документ не попадает на чужие серверы. Работа идёт, пока вкладка открыта. Каждого участника впускаете вы.",
        "Participants connect straight to this computer: the document does not go to any server. The session lasts while the tab is open. You admit every participant.",
    ));
    ui.add_space(8.0);
    ui.add_enabled_ui(!is_busy, |ui| {
        let local = if cfg!(target_os = "macos") {
            language.pick("Только на этом Mac", "Only on this Mac")
        } else {
            language.pick("Только на этом компьютере", "Only on this computer")
        };
        ui.radio_value(network, false, local);
        if ui
            .radio_value(network, true, language.pick("По сети", "Over the network"))
            .changed()
            && address.is_empty()
        {
            *address = own_address().map(|own| own.to_string()).unwrap_or_default();
        }
        Grid::new("coediting-start").num_columns(2).show(ui, |ui| {
            if *network {
                let label =
                    ui.label(language.pick("IPv4 сетевого интерфейса", "Interface IPv4 address"));
                let field = ro_view_kit::singleline(address)
                    .char_limit(15)
                    .desired_width(200.0);
                ui.add(field).labelled_by(label.id);
                ui.end_row();
            }
            let label = ui.label(language.pick("Порт", "Port"));
            let hint = language.pick("любой свободный", "any free port");
            let field = ro_view_kit::singleline(port)
                .char_limit(5)
                .hint_text(hint)
                .desired_width(130.0);
            ui.add(field).labelled_by(label.id);
            ui.end_row();
        });
    });
    let ip = bind_address(*network, address);
    let hint = if !*network {
        language.pick(
            "Приглашения действуют на этом компьютере (127.0.0.1).",
            "Invitations work on this computer only (127.0.0.1).",
        )
    } else if ip.is_none() {
        language.pick(
            "Введите один IPv4-адрес этого компьютера в сети.",
            "Enter one local network IPv4 address.",
        )
    } else {
        language.pick("Порт откроется только на указанном адресе. Участникам нужен доступ к нему через сеть или VPN.", "The port opens only on this address. Participants need access over a network or VPN.")
    };
    weak(ui, kit, hint);
    weak(
        ui,
        kit,
        language.pick(
            "Список отмены начнётся заново.",
            "The undo history starts from scratch.",
        ),
    );
    ui.add_space(12.0);
    let number = match port.trim() {
        "" => Some(0),
        port => port.parse().ok().filter(|port| *port > 0),
    };
    let mut wish = None;
    ui.horizontal(|ui| {
        let is_ready = !is_busy && ip.is_some() && number.is_some();
        let button = Button::new(language.pick("Начать", "Start"));
        if ui.add_enabled(is_ready, button).clicked() {
            wish = ip.zip(number).map(|(ip, port)| Wish::Start(tab, ip, port));
        }
        if ui.button(language.pick("Закрыть", "Close")).clicked() {
            wish = Some(Wish::Close);
        }
        if is_busy {
            ui.add(Spinner::new().size(14.0));
        }
    });
    wish
}

fn manage(ui: &mut Ui, kit: &Kit, tab: TabId, lead: &Lead) -> Option<Wish> {
    let language = kit.language;
    let mut wish = None;
    let bound = lead.local_addr();
    ui.label(tr!(
        language,
        "Сеанс открыт на {bound}",
        "Listening on {bound}"
    ));
    if !bound.ip().is_loopback() {
        ui.horizontal_wrapped(|ui| {
            let label = ui.label(language.pick("Адрес для приглашения", "Invitation address"));
            let mut address = lead.address.clone();
            let field = ro_view_kit::singleline(&mut address)
                .char_limit(253)
                .desired_width(240.0);
            if ui.add(field).labelled_by(label.id).changed() {
                wish = Some(Wish::Address(tab, address));
            }
        });
    }
    ui.add_space(6.0);
    ui.label(language.pick(
        "Скопируйте приглашение и передайте его так же осторожно, как пароль: кто его получил, может попроситься в документ.",
        "Copy an invitation and share it as carefully as a password: whoever has it can ask to join.",
    ));
    ui.horizontal(|ui| {
        let read = language.pick("Приглашение читать", "Invitation to read");
        let edit = language.pick("Приглашение править", "Invitation to edit");
        for (right, title) in [(Right::Read, read), (Right::Edit, edit)] {
            let is_ready = !lead.address.trim().is_empty();
            if ui.add_enabled(is_ready, Button::new(title)).clicked() {
                ui.ctx().copy_text(lead.code(right));
            }
        }
    });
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

fn join(ui: &mut Ui, kit: &Kit, code: &mut String, name: &mut String) -> Option<Wish> {
    let language = kit.language;
    let label = ui.label(language.pick("Приглашение от ведущего", "Invitation from the host"));
    let field = TextEdit::multiline(code)
        .char_limit(4096)
        .desired_rows(4)
        .desired_width(f32::INFINITY);
    ui.add(field).labelled_by(label.id);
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
            "Программа соединится с компьютером ведущего. Он увидит это имя и ваш сетевой адрес.",
            "The program connects to the host computer. The host sees this name and your network address.",
        ),
    );
    ui.add_space(12.0);
    let invite = Invite::read(code);
    if invite.is_none() && !code.trim().is_empty() {
        let text = language.pick("Приглашение неполное.", "The invitation is incomplete.");
        ui.label(RichText::new(text).color(kit.colors.warning));
    }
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
            "Ведущий не отвечает: он закончил работу, адрес не виден из вашей сети или приглашение устарело.",
            "The host does not answer: the session has ended, the address is not reachable from your network or the invitation is out of date.",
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn switching_back_to_local_ignores_the_previous_network_address() {
        assert_eq!(bind_address(false, "192.0.2.3"), Some(Ipv4Addr::LOCALHOST));
        assert_eq!(
            bind_address(true, "192.0.2.3"),
            Some(Ipv4Addr::new(192, 0, 2, 3))
        );
        for invalid in [
            "",
            "localhost",
            "0.0.0.0",
            "127.0.0.1",
            "224.0.0.1",
            "255.255.255.255",
        ] {
            assert_eq!(bind_address(true, invalid), None);
        }
    }
}
