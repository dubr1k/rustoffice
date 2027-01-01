//! Совместная работа через RustOffice Relay. Ведущий решает, кого
//! впустить, и проверяет права участников на своей стороне.

mod conflicts;
mod dialog;
mod follow;
mod lead;
mod roster;
mod setup;
mod spare;

use std::collections::{BTreeMap, HashMap};

use egui::Context;
use ro_coediting::{Invite, Refusal, RelayProfile, RelayStatus, Right};
use ro_documents::OpenDocument;
use ro_i18n::{Language, Localize, Phrase, tr};
use ro_session::Lane;
use ro_shell::{TabId, Target};
use ro_view_kit::People;

use crate::app::App;
use crate::jobs::Report;

use conflicts::{Choice, Conflicts};
use dialog::{Dialog, Wish};
use follow::{Follow, FollowNews, Stage};
use lead::{Door, Lead, LeadNews};
use roster::Roster;
use setup::Setup;

/// Правки понимает только такая же программа.
const PROGRAM: &str = env!("CARGO_PKG_VERSION");
/// Сколько раз начинать заново, если документ меняется во время подготовки.
const MAX_TRIES: u8 = 5;

const SHARING: Phrase = Phrase::new("Подготовка к совместной работе", "Preparing co-editing");
const JOINING: Phrase = Phrase::new("Документ ведущего", "The host document");
const VIEWING: Phrase = Phrase::new(
    "ведущий открыл вам документ только для чтения",
    "the host lets you only read this document",
);

/// Роль вкладки в совместной работе.
enum Role {
    Lead(Box<Lead>),
    Follow(Box<Follow>),
}

impl Role {
    fn roster(&self) -> &Roster {
        match self {
            Self::Lead(own) => &own.roster,
            Self::Follow(own) => &own.roster,
        }
    }

    fn conflicts(&mut self) -> &mut Conflicts {
        match self {
            Self::Lead(own) => &mut own.conflicts,
            Self::Follow(own) => &mut own.conflicts,
        }
    }
}

/// Что вкладка уносит в другое окно.
pub(crate) struct Bond(Role);

/// Итог фоновой подготовки.
pub enum Outcome {
    /// Документ ведущего записан и прочитан заново.
    Shared(u64, Target, Result<(Vec<u8>, OpenDocument), String>),
    /// Участник прочитал документ. Число — номер участия.
    Received(u64, Result<OpenDocument, String>),
}

/// Совместная работа вкладок этого окна.
#[derive(Default)]
pub(crate) struct Coediting {
    roles: HashMap<TabId, Role>,
    /// По выбору ведущего и только в памяти этого окна.
    remembered: Option<String>,
    /// Участие, для которого вкладки ещё нет.
    calling: Vec<Follow>,
    next: u64,
    dialog: Option<Dialog>,
}

/// Что показать в строке состояния.
#[derive(Clone)]
pub struct Sign {
    pub text: String,
    pub is_urgent: bool,
}

impl Coediting {
    fn setup(&mut self, id: TabId) -> Option<&mut Setup> {
        match self.dialog.as_mut()? {
            Dialog::Start { tab, setup } if *tab == id => Some(setup),
            _ => None,
        }
    }

    pub fn is_asking(&self) -> bool {
        self.dialog.is_some()
    }

    pub fn has(&self, id: TabId) -> bool {
        self.roles.contains_key(&id)
    }

    /// Правит ли вкладка чужой документ.
    pub fn is_guest(&self, id: TabId) -> bool {
        matches!(self.roles.get(&id), Some(Role::Follow(_)))
    }

    /// Забывает вкладку. Участники узнают, что работа закончена.
    pub fn forget(&mut self, id: TabId) {
        self.release(id);
    }

    pub fn release(&mut self, id: TabId) -> Option<Bond> {
        if self.setup(id).is_some() {
            self.dialog = None;
        }
        self.roles.remove(&id).map(Bond)
    }

    pub fn accept(&mut self, id: TabId, bond: Bond) {
        self.roles.insert(id, bond.0);
    }

    /// Участники для вида этой вкладки.
    pub fn people(&self, id: TabId) -> People {
        let role = self.roles.get(&id);
        role.map(|own| own.roster().people()).unwrap_or_default()
    }

    /// Имена для журнала правок.
    pub fn names(&self, id: TabId) -> BTreeMap<Lane, String> {
        let role = self.roles.get(&id);
        role.map(|own| own.roster().names()).unwrap_or_default()
    }

    pub fn sign(&self, id: TabId, language: Language) -> Option<Sign> {
        let quiet = |text: String| Sign {
            text,
            is_urgent: false,
        };
        Some(match self.roles.get(&id)? {
            Role::Lead(lead) => match lead.waiting().count() {
                0 if lead.status() != RelayStatus::Ready => Sign {
                    text: language
                        .pick("Нет связи с Relay", "Relay offline")
                        .to_owned(),
                    is_urgent: true,
                },
                0 => {
                    let count = lead.people.iter().filter(|own| own.is_online()).count();
                    quiet(tr!(
                        language,
                        "Участников: {count}",
                        "Participants: {count}"
                    ))
                }
                count => Sign {
                    text: tr!(
                        language,
                        "Просят доступ: {count}",
                        "Asking to join: {count}"
                    ),
                    is_urgent: true,
                },
            },
            Role::Follow(follow) => match (follow.stage, follow.right) {
                (Stage::Live, Right::Edit) => {
                    quiet(language.pick("Совместная правка", "Co-editing").to_owned())
                }
                (Stage::Live, Right::Read) => {
                    quiet(language.pick("Только чтение", "Read only").to_owned())
                }
                (stage, _) => Sign {
                    text: dialog::stage(stage, language),
                    is_urgent: true,
                },
            },
        })
    }
}

/// Почему совместная работа закончилась.
fn reason(refusal: &Refusal, language: Language) -> String {
    let text = match refusal {
        Refusal::Version(version) => {
            return tr!(
                language,
                "у ведущего другая версия программы: {version}, а здесь {PROGRAM}",
                "the host has another version of the program: {version}, this one is {PROGRAM}"
            );
        }
        Refusal::Declined => language.pick("ведущий не впустил вас", "the host declined"),
        Refusal::Full => language.pick(
            "у ведущего больше нет свободных мест",
            "the host has no free places",
        ),
        Refusal::Removed => language.pick(
            "ведущий отключил вас от документа",
            "the host removed you from the document",
        ),
        Refusal::Ended => language.pick(
            "ведущий закончил совместную работу",
            "the host ended the co-editing",
        ),
        Refusal::Forgotten => language.pick(
            "часть общих правок ведущий уже не помнит, попросите его начать совместную работу заново",
            "the host no longer keeps some of the shared edits, ask them to start the co-editing again",
        ),
        Refusal::Broken => language.pick(
            "программы не поняли друг друга, войдите по приглашению ещё раз",
            "the programs did not understand each other, join with the invitation again",
        ),
    };
    text.to_owned()
}

impl App {
    /// Открывает окно совместной работы для активной вкладки.
    pub(crate) fn show_coediting(&mut self) {
        let Some(id) = self.window.active_id() else {
            return;
        };
        self.coediting.dialog = Some(match self.coediting.roles.contains_key(&id) {
            true => Dialog::Manage {
                tab: id,
                copied: None,
            },
            false => Dialog::start(id, self.coediting.remembered.clone()),
        });
    }

    /// Открывает окно, где вставляют приглашение.
    pub(crate) fn ask_invite(&mut self) {
        let name = self.shared.settings.author.clone();
        self.coediting.dialog = Some(match self.coediting.calling.last() {
            Some(call) => Dialog::Calling(call.number),
            None => Dialog::join(name),
        });
    }

    pub(crate) fn show_coediting_dialog(&mut self, ctx: &Context) {
        let Some(mut dialog) = self.coediting.dialog.take() else {
            return;
        };
        let wish = dialog.show(ctx, &self.shared.kit, &self.coediting, &self.window);
        self.coediting.dialog = Some(dialog);
        let Some(wish) = wish else { return };
        self.fulfil(ctx, wish);
        ctx.request_repaint();
    }

    fn fulfil(&mut self, ctx: &Context, wish: Wish) {
        let language = self.window.language;
        match wish {
            Wish::Close => {
                self.coediting.dialog = None;
                self.wants_focus = true;
            }
            Wish::Start(id, profile) => self.start_leading(ctx, id, profile),
            Wish::AskInvite => self.ask_invite(),
            Wish::ForgetProfile => self.coediting.remembered = None,
            Wish::Finish(id) => {
                self.coediting.forget(id);
                if let Some(tab) = self.window.tab_mut(id) {
                    tab.document.leave();
                    tab.document.set_viewing(None);
                }
                self.coediting.dialog = None;
                self.wants_focus = true;
            }
            Wish::Admit(id, index, right) => {
                let last = self.window.tab_mut(id).map(|tab| tab.document.seen());
                if let Some(Role::Lead(lead)) = self.coediting.roles.get_mut(&id)
                    && let Some(LeadNews::Joined(name)) =
                        lead.admit(index, right, last.unwrap_or_default())
                {
                    let text = tr!(language, "Участник «{name}» вошёл.", "“{name}” joined.");
                    self.say(ctx, text);
                }
            }
            Wish::Remove(id, index) => {
                if let Some(Role::Lead(lead)) = self.coediting.roles.get_mut(&id) {
                    lead.remove(index);
                }
            }
            Wish::Right(id, index, right) => {
                if let Some(Role::Lead(lead)) = self.coediting.roles.get_mut(&id) {
                    lead.set_right(index, right);
                }
            }
            Wish::Join(invite, name) => self.join_by(ctx, *invite, &name),
            Wish::Cancel(number) => {
                self.coediting.calling.retain(|own| own.number != number);
                self.coediting.dialog = None;
                self.wants_focus = true;
            }
            Wish::Visit(id, lane) => {
                if let Some(tab) = self.window.tab_mut(id)
                    && tab.document.visit(lane)
                {
                    self.coediting.dialog = None;
                    self.wants_focus = true;
                }
            }
            Wish::Resolve(id, choice) => {
                let role = self.coediting.roles.get_mut(&id);
                let Some(conflicts) = role.map(Role::conflicts) else {
                    return;
                };
                match choice {
                    Choice::Clear => conflicts.clear(),
                    Choice::Keep(replacement) => {
                        conflicts.resolve(replacement);
                    }
                    Choice::Restore(replacement) => {
                        if conflicts.can_restore(replacement) {
                            let restored = self
                                .window
                                .tab_mut(id)
                                .is_some_and(|tab| tab.document.restore_replacement(replacement));
                            let result = if restored {
                                conflicts.resolve(replacement);
                                self.macros.overlook(id);
                                language.pick(
                                    "Прежнее значение возвращено для всех участников. Решение можно отменить.",
                                    "Previous value restored for everyone. You can undo this decision.",
                                )
                            } else {
                                language.pick(
                                    "Эту правку уже нельзя вернуть отдельно. Общий документ не изменён.",
                                    "This edit can no longer be restored separately. The shared document is unchanged.",
                                )
                            };
                            self.say(ctx, result.to_owned());
                        }
                    }
                    Choice::Open => {
                        if let Some(copy) = conflicts.own_version.take() {
                            self.open_own_copy(id, *copy);
                            self.coediting.dialog = None;
                            self.wants_focus = true;
                        }
                    }
                }
            }
            Wish::Hurry(id) => {
                if let Some(Role::Follow(follow)) = self.coediting.roles.get(&id) {
                    follow.hurry();
                }
            }
        }
    }

    fn start_leading(&mut self, ctx: &Context, id: TabId, profile: RelayProfile) {
        // Начатая ячейка входит в документ до его записи.
        if !self.settle(id) {
            return;
        }
        let Some(tab) = self.window.tab(id) else {
            return;
        };
        let door = match Door::open(ctx, profile, tab.document.kind()) {
            Ok(door) => door,
            Err(error) => {
                let text = tr!(
                    self.window.language,
                    "не удалось начать подключение к RustOffice Relay — {error}",
                    "could not start connecting to RustOffice Relay — {error}"
                );
                return self.complain(&text);
            }
        };
        self.coediting.next += 1;
        let number = self.coediting.next;
        if let Some(setup) = self.coediting.setup(id) {
            setup.connect(door, number);
        }
    }

    fn prepare_sharing(&mut self, id: TabId, number: u64) {
        let language = self.window.language;
        let options = self.options();
        let Some(tab) = self.window.tab(id) else {
            return;
        };
        let (target, document) = (tab.target(), tab.document.clone());
        self.jobs.start(SHARING, None, move || {
            let shared = document.share(&options);
            let shared = shared.map_err(|error| error.localize(language));
            Report::Coediting(Box::new(Outcome::Shared(number, target, shared)))
        });
    }

    fn join_by(&mut self, ctx: &Context, invite: Invite, name: &str) {
        self.coediting.next += 1;
        let number = self.coediting.next;
        match Follow::call(ctx, number, invite, name) {
            Ok(follow) => {
                self.coediting.calling.push(follow);
                self.coediting.dialog = Some(Dialog::Calling(number));
            }
            Err(error) => self.complain(&error.to_string()),
        }
    }

    pub(crate) fn coediting_ready(&mut self, ctx: &Context, outcome: Outcome) {
        match outcome {
            Outcome::Shared(number, target, result) => {
                self.shared_ready(ctx, number, target, result)
            }
            Outcome::Received(number, result) => self.received_ready(ctx, number, result),
        }
    }

    fn shared_ready(
        &mut self,
        ctx: &Context,
        number: u64,
        target: Target,
        result: Result<(Vec<u8>, OpenDocument), String>,
    ) {
        let (id, language) = (target.tab, self.window.language);
        // Начало могли отменить и запустить снова для той же вкладки.
        let Some(setup) = self.coediting.setup(id) else {
            return;
        };
        let Some(opening) = setup.take(number) else {
            return;
        };
        let (start, document) = match result {
            Ok(ready) => ready,
            Err(error) => return self.complain(&error),
        };
        let Some(tab) = self.window.tab_mut(id) else {
            return;
        };
        if tab.target() != target {
            if opening.tries == MAX_TRIES {
                return self.complain(language.pick(
                    "документ меняется, пока программа готовит его для участников; остановите правку и повторите",
                    "the document keeps changing while it is being prepared, stop editing and try again",
                ));
            }
            setup.retry(opening);
            return self.prepare_sharing(id, number);
        }
        self.coediting.remembered = setup.remembered();
        self.swap_document(id, document);
        let Some(tab) = self.window.tab_mut(id) else {
            return;
        };
        let author = self.shared.settings.author.trim();
        let name = match author {
            "" => language.pick("Ведущий", "Host"),
            author => author,
        };
        let lead = Lead::new(opening.door, name, start, &mut tab.document);
        self.coediting.roles.insert(id, Role::Lead(Box::new(lead)));
        self.coediting.dialog = Some(Dialog::Manage {
            tab: id,
            copied: None,
        });
        ctx.request_repaint();
    }

    /// Ставит во вкладку документ с тем же содержимым, но с новыми номерами.
    fn swap_document(&mut self, id: TabId, document: OpenDocument) {
        let Some(tab) = self.window.tab_mut(id) else {
            return;
        };
        let old = tab.swap(document).id();
        self.inspector.forget(old);
        // Прокрутка и выделение относились к прежним номерам.
        self.views.remove(&id);
        self.assistant.forget(id);
        self.agents.forget(id);
        self.macros.overlook(id);
        self.recognized.retain(|(target, ..)| target.tab != id);
    }

    fn received_ready(&mut self, ctx: &Context, number: u64, result: Result<OpenDocument, String>) {
        let language = self.window.language;
        let is_same = |role: &Role| matches!(role, Role::Follow(own) if own.number == number);
        let known = self.coediting.roles.iter().find(|(_, role)| is_same(role));
        let known = known.map(|(id, _)| *id);
        let mut document = match result {
            Ok(document) => document,
            Err(error) => {
                self.coediting.calling.retain(|own| own.number != number);
                if let Some(id) = known {
                    self.stop_following(id);
                }
                return self.complain(&error);
            }
        };
        if let Some(id) = known {
            // Ведущий прислал документ заново.
            self.keep_own_copy(id);
            if let Some(Role::Follow(follow)) = self.coediting.roles.get_mut(&id) {
                follow.attach(&mut document);
                let is_reader = follow.right == Right::Read;
                document.set_viewing(is_reader.then_some(VIEWING));
            }
            self.swap_document(id, document);
            return ctx.request_repaint();
        }
        let mut calling = self.coediting.calling.iter();
        let Some(index) = calling.position(|own| own.number == number) else {
            return;
        };
        let mut follow = self.coediting.calling.remove(index);
        follow.attach(&mut document);
        if follow.right == Right::Read {
            document.set_viewing(Some(VIEWING));
        }
        let kind = document.kind().name().get(language);
        let name = tr!(language, "{kind} ведущего", "Host {kind}");
        let id = self.window.open(name, None, document);
        self.coediting
            .roles
            .insert(id, Role::Follow(Box::new(follow)));
        self.coediting.dialog = None;
        self.wants_focus = true;
        ctx.request_repaint();
    }

    /// Правки, которых ведущий не получил, остаются в отдельной вкладке.
    fn keep_own_copy(&mut self, id: TabId) {
        let language = self.window.language;
        let Some(tab) = self.window.tab_mut(id) else {
            return;
        };
        if !tab.document.has_pending() {
            return;
        }
        let copy = tab.document.clone();
        self.open_own_copy(id, copy);
        self.window.activate(id);
        self.complain(language.pick(
            "ваши последние правки не вошли в общий документ, они остались в отдельной вкладке",
            "your last edits did not get into the shared document, they are kept in a separate tab",
        ));
    }

    fn open_own_copy(&mut self, id: TabId, mut copy: OpenDocument) {
        let language = self.window.language;
        let Some(tab) = self.window.tab(id) else {
            return;
        };
        copy.leave();
        copy.set_viewing(None);
        copy.mark_unsaved();
        let name = &tab.name;
        let name = tr!(language, "{name} (моя копия)", "{name} (my copy)");
        self.window.open(name, None, copy);
    }

    /// Документ остаётся на экране обычной копией.
    fn stop_following(&mut self, id: TabId) {
        self.coediting.roles.remove(&id);
        if let Some(tab) = self.window.tab_mut(id) {
            tab.document.leave();
            tab.document.set_viewing(None);
            tab.document.mark_unsaved();
        }
    }

    /// Один кадр совместной работы всех вкладок окна.
    pub(crate) fn coedit(&mut self, ctx: &Context) {
        if let Some(Dialog::Start { tab, setup }) = self.coediting.dialog.as_mut()
            && let Some(number) = setup.prepare()
        {
            let id = *tab;
            self.prepare_sharing(id, number);
        }
        self.lead_tabs(ctx);
        self.follow_tabs(ctx);
        self.await_hosts(ctx);
    }

    fn lead_tabs(&mut self, ctx: &Context) {
        let language = self.window.language;
        let mut news = Vec::new();
        let mut lost = Vec::new();
        for (id, role) in &mut self.coediting.roles {
            let Role::Lead(lead) = role else { continue };
            let Some(tab) = self.window.tab_mut(*id) else {
                continue;
            };
            if !lead.fits(&mut tab.document) {
                lost.push(*id);
                continue;
            }
            let before = tab.document.revision();
            let own = lead.tend(ctx, &mut tab.document);
            news.extend(own.into_iter().map(|item| (*id, item)));
            if tab.document.revision() != before {
                self.macros.overlook(*id);
                ctx.request_repaint();
            }
        }
        for id in lost {
            self.coediting.roles.remove(&id);
            self.complain(language.pick(
                "документ во вкладке заменён, совместная работа закончена",
                "the document in the tab was replaced, the co-editing has ended",
            ));
        }
        for (id, item) in news {
            match item {
                LeadNews::Knock(name) => self.say(
                    ctx,
                    tr!(
                        language,
                        "«{name}» просит доступ к документу.",
                        "“{name}” asks to join the document."
                    ),
                ),
                LeadNews::Joined(name) => {
                    self.say(
                        ctx,
                        tr!(language, "Участник «{name}» вошёл.", "“{name}” joined."),
                    );
                }
                LeadNews::Left(name) => {
                    self.say(
                        ctx,
                        tr!(language, "Участник «{name}» вышел.", "“{name}” left."),
                    );
                }
                LeadNews::Recovered(name) => {
                    let text = tr!(
                        language,
                        "правка участника «{name}» сбила программу; документ восстановлен, участник отключён",
                        "an edit by “{name}” broke the program; the document is recovered, the participant is removed"
                    );
                    self.complain(&text);
                }
                LeadNews::Damaged => {
                    self.coediting.forget(id);
                    self.complain(language.pick(
                        "правка участника повредила документ, совместная работа закончена; закройте вкладку без сохранения и откройте файл или черновик",
                        "an edit by a participant damaged the document, the co-editing has ended; close the tab without saving and open the file or the draft",
                    ));
                }
            }
        }
    }

    fn follow_tabs(&mut self, ctx: &Context) {
        let mut all = Vec::new();
        for (id, role) in &mut self.coediting.roles {
            let Role::Follow(follow) = role else { continue };
            let Some(tab) = self.window.tab_mut(*id) else {
                continue;
            };
            let before = tab.document.revision();
            let is_lost = follow.stage == Stage::Live && !follow.fits(&mut tab.document);
            if is_lost {
                all.push((*id, follow.number, vec![FollowNews::Ended(Refusal::Broken)]));
                continue;
            }
            let news = follow.tend(ctx, Some(&mut tab.document));
            // Подтверждённые правки уже у ведущего, терять при закрытии нечего.
            // Свой файл с копией — другое дело.
            if tab.source.is_none() && follow.stage == Stage::Live && !tab.document.has_pending() {
                tab.document.mark_delivered();
            }
            if tab.document.revision() != before {
                self.macros.overlook(*id);
                ctx.request_repaint();
            }
            all.push((*id, follow.number, news));
        }
        for (id, number, news) in all {
            for item in news {
                self.heard_by_guest(ctx, Some(id), number, item);
            }
        }
    }

    fn await_hosts(&mut self, ctx: &Context) {
        let mut all = Vec::new();
        for follow in &mut self.coediting.calling {
            let news = follow.tend(ctx, None).into_iter();
            all.extend(news.map(|item| (follow.number, item)));
        }
        for (number, item) in all {
            self.heard_by_guest(ctx, None, number, item);
        }
    }

    fn heard_by_guest(&mut self, ctx: &Context, id: Option<TabId>, number: u64, item: FollowNews) {
        let language = self.window.language;
        match item {
            FollowNews::Document(start) => self.jobs.start(JOINING, None, move || {
                let document = OpenDocument::read_shared(&start);
                let document = document.map_err(|error| error.localize(language));
                Report::Coediting(Box::new(Outcome::Received(number, document)))
            }),
            FollowNews::Clashed(clash) => {
                self.say(ctx, conflicts::sentence(clash.label, clash.loss, language));
            }
            FollowNews::Returned(count) => self.say(
                ctx,
                tr!(
                    language,
                    "Связь вернулась. Не сошлось правок: {count}. Список и ваша версия — в окне «Совместная работа».",
                    "You are back online. Edits that did not agree: {count}. The list and your version are in the “Co-editing” window."
                ),
            ),
            FollowNews::Right(right) => {
                if let Some(tab) = id.and_then(|id| self.window.tab_mut(id)) {
                    let is_reader = right == Right::Read;
                    tab.document.set_viewing(is_reader.then_some(VIEWING));
                    let text = match is_reader {
                        true => VIEWING.get(language),
                        false => language.pick(
                            "ведущий разрешил вам править документ",
                            "the host lets you edit the document",
                        ),
                    };
                    self.say(ctx, crate::dialogs::sentence(text));
                }
            }
            FollowNews::Diverged => self.say(
                ctx,
                language
                    .pick(
                        "Копия разошлась с документом ведущего, получаем его заново.",
                        "The copy no longer matches the host document, getting it again.",
                    )
                    .to_owned(),
            ),
            FollowNews::Ended(refusal) => {
                self.coediting.calling.retain(|own| own.number != number);
                if matches!(self.coediting.dialog, Some(Dialog::Calling(own)) if own == number) {
                    self.coediting.dialog = None;
                }
                let mut text = reason(&refusal, language);
                if let Some(id) = id {
                    self.stop_following(id);
                    text += language.pick(
                        "; документ остался обычной копией",
                        "; the document stays as an ordinary copy",
                    );
                }
                self.complain(&text);
            }
        }
    }
}

#[cfg(test)]
mod tests;
