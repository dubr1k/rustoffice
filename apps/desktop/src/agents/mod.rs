//! Доступ внешних агентов к открытым вкладкам.
//!
//! Вкладку открывает агенту человек, и только на время работы программы. Агент
//! читает документ вместе с несохранёнными правками и предлагает свои. Окно
//! показывает предложение целиком: применить его или отказать решает человек.

mod activity;
mod chat;
mod chooser;
mod icons;
mod launch;
mod link;
mod review;
mod run;

use std::collections::{HashMap, HashSet};
use std::path::Path;

use egui::Context;
use ro_agent_access::contract::{Decision, ProposeRequest, TabInfo};
use ro_agent_access::window::{OpenTab, address, closed_tab};
use ro_agent_access::{Call, Draft, Engine, Failure, Request as Order, Response, proposal_mark};
use ro_commands::ErrorCode;
use ro_i18n::{Phrase, tr};
use ro_session::Author;
use ro_shell::{Panel, Tab, TabId};
use ro_storage::Fingerprint;
use ro_tasks::Cancel;

pub(crate) use link::{Caller, Incoming, Link};
pub(crate) use review::show;

use crate::app::App;
use crate::jobs::Report;
use crate::request::Request;

/// Только для чата, его меню и проверки правок. Тему документа не меняем.
pub(crate) fn chat_visuals() -> egui::Visuals {
    use egui::Color32;
    let mut v = egui::Visuals::dark();
    v.panel_fill = Color32::from_rgb(9, 9, 10);
    v.window_fill = Color32::from_rgb(21, 21, 23);
    v.window_stroke.color = Color32::from_gray(52);
    v.widgets.noninteractive.bg_stroke.color = Color32::from_gray(31);
    v.widgets.inactive.weak_bg_fill = Color32::from_gray(32);
    v.widgets.noninteractive.fg_stroke.color = Color32::from_gray(235);
    v.weak_text_color = Some(Color32::from_gray(168));
    v.hyperlink_color = Color32::from_rgb(111, 209, 210);
    v.selection.stroke.color = v.hyperlink_color;
    v.selection.bg_fill = Color32::from_rgb(23, 55, 59);
    v
}

/// Нажатие в разделе агента.
#[derive(Debug, Clone, Copy)]
pub enum Verdict {
    Accept,
    Refuse,
    Revise,
}

impl From<Verdict> for Request {
    fn from(verdict: Verdict) -> Self {
        Self::Agent(verdict)
    }
}

/// Выбор фиксируется до фоновой сборки шаблона, без доступа и переписки исходной вкладки.
#[derive(Debug, Clone)]
pub struct Presentation {
    pub agent: &'static str,
    pub template: Option<&'static ro_templates::Template>,
    pub task: String,
}

/// Предложение агента, которое ждёт решения.
pub(crate) struct Offer {
    draft: Draft,
    page: usize,
    preview: review::Preview,
    comment: Option<String>,
    key: String,
    mark: Fingerprint,
}

/// Собранное предложение вместе с тем, кто ждёт ответа.
pub struct Arrival {
    offer: Offer,
    caller: Caller,
}

/// Вкладки окна, открытые агентам.
#[derive(Default)]
pub(crate) struct Agents {
    open: HashSet<TabId>,
    offers: HashMap<TabId, Offer>,
    activity: HashMap<TabId, activity::Activity>,
    chooser: chooser::Chooser,
}

/// Доступ и предложение, которые переезжают вместе с вкладкой.
pub(crate) struct Passage {
    is_open: bool,
    offer: Option<Offer>,
    activity: Option<activity::Activity>,
}

impl Agents {
    pub(crate) fn shows_chat(&self, id: TabId) -> bool {
        self.chooser.shown && !self.offers.contains_key(&id)
    }

    pub fn is_open(&self, id: TabId) -> bool {
        self.open.contains(&id)
    }

    pub fn is_needed(&self) -> bool {
        !self.open.is_empty()
    }

    pub fn offer(&self, id: TabId) -> Option<&Offer> {
        self.offers.get(&id)
    }
    pub(crate) fn prepare_presentation(&mut self, id: TabId, brief: Presentation) {
        let activity = self.activity.entry(id).or_default();
        activity.agent = Some(brief.agent);
        activity.whole_document = true;
        activity.task = brief.task;
    }

    /// Забывает закрытую вкладку.
    pub fn forget(&mut self, id: TabId) {
        self.activity.remove(&id);
        self.open.remove(&id);
        self.offers.remove(&id);
    }

    pub fn close_all(&mut self) {
        for activity in self.activity.values_mut() {
            activity.revoke();
        }
        self.open.clear();
        self.offers.clear();
    }

    pub fn release(&mut self, id: TabId) -> Passage {
        Passage {
            activity: self.activity.remove(&id),
            is_open: self.open.remove(&id),
            offer: self.offers.remove(&id),
        }
    }

    pub fn accept(&mut self, id: TabId, passage: Passage) {
        if let Some(activity) = passage.activity {
            self.activity.insert(id, activity);
        }
        if passage.is_open {
            self.open.insert(id);
        }
        if let Some(offer) = passage.offer {
            self.offers.insert(id, offer);
        }
    }
}

impl App {
    /// Открытые агентам вкладки этого окна.
    pub(crate) fn tabs_for_agents(&self) -> Vec<TabInfo> {
        let active = self.window.active_id();
        let tabs = self.window.tabs().iter();
        let open = tabs.filter(|tab| self.agents.is_open(tab.id()));
        open.map(|tab| TabInfo {
            path: address(tab.id().value()),
            name: tab.name.clone(),
            kind: tab.document.kind().id().to_owned(),
            active: active == Some(tab.id()),
            unsaved: tab.document.is_dirty(),
            file: home(tab).map(|path| path.to_string_lossy().into_owned()),
        })
        .collect()
    }

    /// Открытая агентам вкладка с этим номером.
    pub(crate) fn find_for_agent(&self, number: u64) -> Option<TabId> {
        let mut open = self.agents.open.iter().copied();
        open.find(|id| id.value() == number && self.window.tab(*id).is_some())
    }

    /// Выполняет запрос агента в фоне на снимке документа.
    pub(crate) fn serve_agent(
        &mut self,
        id: TabId,
        order: Order,
        incoming: Incoming,
        launch: [u8; 16],
    ) {
        let Incoming { ask, caller } = incoming;
        let Some(tab) = self.window.tab_mut(id) else {
            return caller.answer(Err(closed_tab()));
        };
        // Пока агент думает, человек правит дальше: предложение перенесут
        // через его правки.
        tab.document.host();
        let tab = &*tab;
        let mut document = tab.document.clone();
        document.sketch();
        let open = OpenTab::new(id.value(), document, home(tab), &launch);
        // Предложение читает человек, поэтому пояснения к нему на языке окна.
        let language = match &order {
            Order::Propose(_) => self.window.language,
            order => order.language().unwrap_or(self.window.language),
        };
        let receipt = self.agents.activity.entry(id).or_default().request(&order);
        let engine = Engine::for_tab(open, &ask.folder, language);
        let cancel = Cancel::new();
        let title = Phrase::new("Запрос агента", "Agent request");
        self.jobs.start(title, Some(cancel.clone()), move || {
            let call = Call {
                cancel: &cancel,
                report: &|_| {},
            };
            let Order::Propose(request) = &order else {
                let response = engine.run(&order, &call);
                receipt.finish(response.is_ok());
                caller.answer(response);
                return Report::Served;
            };
            match engine.draft(request, &call) {
                Ok(draft) => {
                    receipt.finish(true);
                    let offer = Offer {
                        draft,
                        page: 0,
                        preview: Default::default(),
                        comment: None,
                        key: request.key.clone(),
                        mark: proposal_mark(request),
                    };
                    Report::Offered(id, Box::new(Arrival { offer, caller }))
                }
                Err(failure) => {
                    receipt.finish(false);
                    caller.answer(Err(failure));
                    Report::Served
                }
            }
        });
    }

    /// Показывает готовое предложение. За время проверки документ, доступ и
    /// очередь могли измениться.
    pub(crate) fn offered(&mut self, ctx: &Context, id: TabId, arrival: Arrival) {
        let Arrival { mut offer, caller } = arrival;
        let Some(tab) = self
            .window
            .tab(id)
            .filter(|_| self.agents.open.contains(&id))
        else {
            return caller.answer(Err(closed_tab()));
        };
        if let Some(known) = self.shared.link.known(id, &offer.key, offer.mark) {
            return caller.answer(known.map(Response::Propose));
        }
        if !offer.draft.follow(&tab.document) {
            let result = offer.draft.result(Decision::Outdated);
            return caller.answer(Ok(Response::Propose(result)));
        }
        if self.agents.offers.contains_key(&id) {
            let message = Phrase::new(
                "пользователь ещё не решил о прошлом предложении для этой вкладки",
                "the user has not decided on the previous suggestion for this tab yet",
            );
            return caller.answer(Err(Failure::new(ErrorCode::Conflict, &message)));
        }
        let name = tab.name.clone();
        let result = offer.draft.result(Decision::Waiting);
        caller.answer(Ok(Response::Propose(result.clone())));
        let key = offer.key.clone();
        self.shared.link.remember(id, key, offer.mark, result);
        self.agents.offers.insert(id, offer);
        self.agents
            .activity
            .entry(id)
            .or_default()
            .record("Передано на проверку", "Submitted for review");
        let text = tr!(
            self.window.language,
            "Агент предлагает правки в «{name}». Они ждут в панели помощника.",
            "An agent suggests changes to “{name}”. They are waiting in the assistant panel."
        );
        self.say(ctx, text);
    }

    /// Переносит предложения вслед за правками документа. Те, что спорят с
    /// новыми правками, убирает.
    pub(crate) fn check_offers(&mut self, ctx: &Context) {
        let window = &self.window;
        let stale = self.agents.offers.iter_mut().filter_map(|(id, offer)| {
            let tab = window.tab(*id);
            let is_good = tab.is_some_and(|tab| offer.draft.follow(&tab.document));
            if offer.draft.visual.is_none() {
                offer.preview = Default::default();
            }
            (!is_good).then_some(*id)
        });
        let stale: Vec<TabId> = stale.collect();
        for id in stale {
            self.settle_offer(id, Decision::Outdated);
            let text = self.window.language.pick(
                "Новые правки документа заняли те же места, предложение агента снято. Он сможет предложить правки заново.",
                "New edits took the same places, so the agent's suggestion was withdrawn. It can suggest again.",
            );
            self.say(ctx, text.to_owned());
        }
    }

    pub(crate) fn judge(&mut self, ctx: &Context, verdict: Verdict) {
        let Some(id) = self.window.active_id() else {
            return;
        };
        self.wants_focus = true;
        if matches!(verdict, Verdict::Refuse) {
            self.settle_offer(id, Decision::Rejected);
            return;
        }
        let language = self.window.language;
        if matches!(verdict, Verdict::Revise) {
            let Some(offer) = self.settle_offer(id, Decision::Rejected) else {
                return;
            };
            let activity = self.agents.activity.entry(id).or_default();
            // Предложение может прийти до последней строки ответа клиента.
            activity.run = None;
            activity.progress.clear();
            activity.streaming = false;
            activity.chat.finish(offer.draft.note.unwrap_or_default());
            activity.chat.revise(&offer.draft.plan.changes);
            if !activity.task.is_empty() {
                activity.task.push_str("\n\n");
            }
            activity.task.push_str(language.pick(
                "Правки не приняты. Предложи новый вариант: ",
                "The edits were not applied. Propose a revised version: ",
            ));
            activity
                .task
                .push_str(offer.comment.as_deref().unwrap_or_default().trim());
            activity.tray = chooser::Tray::Chat;
            self.agents.chooser.shown = true;
            self.wants_focus = false;
            ctx.request_repaint();
            return;
        }
        let Some(offer) = self.settle_offer(id, Decision::Accepted) else {
            return;
        };
        let Some(tab) = self.window.tab_mut(id) else {
            return;
        };
        let plan = offer.draft.plan;
        let done = tab
            .document
            .act_as(Author::Agent, |document| plan.apply(document));
        match done {
            Ok(()) => {
                self.agents
                    .activity
                    .entry(id)
                    .or_default()
                    .record("Изменения применены", "Changes applied");
                self.macros.overlook(id);
                let text = language.pick(
                    "Правки агента применены. Их можно отменить одним шагом.",
                    "The agent's changes are applied. They can be undone in one step.",
                );
                self.say(ctx, text.to_owned());
            }
            Err(error) => {
                self.agents
                    .activity
                    .entry(id)
                    .or_default()
                    .record("Правки не применены", "Edits not applied");
                self.shared.link.decide(id, &offer.key, Decision::Outdated);
                self.complain(&ro_i18n::Localize::localize(&error, language));
            }
        }
    }

    fn settle_offer(&mut self, id: TabId, decision: Decision) -> Option<Offer> {
        let offer = self.agents.offers.remove(&id)?;
        match decision {
            Decision::Rejected => self
                .agents
                .activity
                .entry(id)
                .or_default()
                .record("Отклонено", "Rejected"),
            Decision::Outdated => self
                .agents
                .activity
                .entry(id)
                .or_default()
                .record("Предложение устарело", "Proposal expired"),
            _ => {}
        }
        self.shared.link.decide(id, &offer.key, decision);
        Some(offer)
    }

    fn revoke_agent_access(&mut self, id: TabId) {
        self.agents.open.remove(&id);
        self.settle_offer(id, Decision::Rejected);
        if !self.coediting.has(id)
            && let Some(tab) = self.window.tab_mut(id)
        {
            tab.document.leave();
        }
    }

    /// Открывает активную вкладку агентам или закрывает её.
    pub(crate) fn share_with_agents(&mut self, ctx: &Context) {
        let Some(id) = self.window.active_id() else {
            return;
        };
        let language = self.window.language;
        if self.folder.is_none() {
            return self.complain(language.pick(
                "папка данных программы недоступна, агенты не смогут найти окно",
                "the program data folder is not available, agents cannot find the window",
            ));
        }
        if self.agents.is_open(id) {
            self.revoke_agent_access(id);
            if let Some(activity) = self.agents.activity.get_mut(&id) {
                activity.revoke();
            }
            let text = language.pick(
                "Вкладка закрыта для агентов.",
                "The tab is closed to agents.",
            );
            return self.say(ctx, text.to_owned());
        }
        self.agents.open.insert(id);
        if !self.window.panels.shows(Panel::Assistant) {
            self.window.panels.toggle(Panel::Assistant);
        }
        let text = language.pick(
            "Агенты на этом компьютере видят вкладку. Правки применяете только вы.",
            "Agents on this computer can see the tab. Only you apply changes.",
        );
        self.say(ctx, text.to_owned());
    }

    /// Канал не открылся: доступ закрывается, причина на экране.
    pub(crate) fn lose_agents(&mut self, reason: &std::io::Error) {
        self.agents.close_all();
        let text = tr!(
            self.window.language,
            "доступ агентов не включён: {reason}",
            "agent access was not turned on: {reason}"
        );
        self.complain(&text);
    }
}

/// Предложение, о котором окно уже знает.
pub(crate) fn repeated(
    link: &Link,
    tab: TabId,
    request: &ProposeRequest,
) -> Option<Result<Response, Failure>> {
    let known = link.known(tab, &request.key, proposal_mark(request))?;
    Some(known.map(Response::Propose))
}

fn home(tab: &Tab) -> Option<&Path> {
    tab.home().map(|source| source.path.as_path())
}
