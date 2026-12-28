//! Несколько окон одной программы.
//!
//! Каждое окно — самостоятельный [`App`] со своими вкладками, панелями и
//! фоновой работой. Общее ([`Shared`]) одно на всех и переходит к окну на время
//! его кадра. Главное окно система открывает первой и закрывает последним:
//! вместе с ним кончается программа. Поэтому, когда закрывают главное, его
//! место занимает другое окно.

use std::mem::swap;
use std::path::PathBuf;

use egui::{Context, Ui, ViewportBuilder, ViewportCommand, ViewportId, ViewportInfo};
use ro_agent_access::contract::TabsResult;
use ro_agent_access::window::{closed_tab, tab_of};
use ro_agent_access::{Request as Order, Response};
use ro_i18n::Language;
use ro_shell::{TabId, Theme};

use crate::agents::{Incoming, repeated};
use crate::app::App;

/// Вид нового окна.
pub fn frame() -> ViewportBuilder {
    let builder = ViewportBuilder::default()
        .with_title("RustOffice")
        .with_app_id("rustoffice")
        .with_inner_size([1280.0, 820.0])
        .with_min_inner_size([560.0, 400.0])
        .with_drag_and_drop(true);
    if let Some(icon) = crate::window_icon() {
        return builder.with_icon(icon);
    }
    builder
}

/// Другое открытое окно, каким его видит это.
#[derive(Debug, Clone)]
pub(crate) struct Neighbour {
    pub id: ViewportId,
    pub title: String,
    /// Открытые в нём файлы.
    pub files: Vec<PathBuf>,
}

/// Просьба, которую одно окно не выполнит само.
pub(crate) enum Errand {
    /// Открыть ещё одно окно.
    Open,
    /// Перенести вкладку. Без окна — в новое.
    Move(TabId, Option<ViewportId>),
    /// Показать файл, открытый в другом окне, и место в нём.
    Reveal(PathBuf, Option<String>),
    /// Закрыть программу со всеми окнами.
    Quit,
}

struct Other {
    id: ViewportId,
    app: App,
}

/// Все окна программы.
pub struct Windows {
    main: App,
    others: Vec<Other>,
    frame: ViewportBuilder,
    /// Сколько дополнительных окон открывали за этот запуск.
    opened: u64,
    /// Окно, в котором работали последним. Ему достаются команды системного
    /// меню и файлы от повторных запусков.
    current: ViewportId,
    look: (Theme, Language),
    /// Программа закрывается, окна по очереди спрашивают о правках.
    is_quitting: bool,
    /// Окно, которое сейчас спрашивает.
    asked: Option<ViewportId>,
}

impl Windows {
    /// После штатного закрытия всех окон.
    pub fn finish_updates(&mut self) {
        self.main.shared.updates.finish(self.main.window.language);
    }
    pub fn new(main: App) -> Self {
        Self {
            look: main.look(),
            main,
            others: Vec::new(),
            frame: frame(),
            opened: 0,
            current: ViewportId::ROOT,
            is_quitting: false,
            asked: None,
        }
    }

    /// Один кадр всех окон.
    pub fn show(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        self.route(&ctx);
        self.serve_agents(&ctx);
        self.introduce();
        self.main.show(ui);
        self.follow(ViewportId::ROOT);
        for index in 0..self.others.len() {
            let other = &mut self.others[index];
            let id = other.id;
            swap(&mut self.main.shared, &mut other.app.shared);
            ctx.show_viewport_immediate(id, self.frame.clone(), |ui, _| other.app.show(ui));
            swap(&mut self.main.shared, &mut other.app.shared);
            self.follow(id);
        }
        self.run_errands(&ctx);
        match self.is_quitting {
            true => self.keep_quitting(&ctx),
            false => self.remove_closed(&ctx),
        }
    }

    fn app(&mut self, id: ViewportId) -> Option<&mut App> {
        if id == ViewportId::ROOT {
            return Some(&mut self.main);
        }
        let mut others = self.others.iter_mut();
        others
            .find(|other| other.id == id)
            .map(|other| &mut other.app)
    }

    fn all(&self) -> impl Iterator<Item = (ViewportId, &App)> {
        let others = self.others.iter().map(|other| (other.id, &other.app));
        std::iter::once((ViewportId::ROOT, &self.main)).chain(others)
    }

    fn all_mut(&mut self) -> impl Iterator<Item = (ViewportId, &mut App)> {
        let others = self.others.iter_mut();
        let others = others.map(|other| (other.id, &mut other.app));
        std::iter::once((ViewportId::ROOT, &mut self.main)).chain(others)
    }

    /// Отдаёт системные команды и файлы окну, в котором работают.
    fn route(&mut self, ctx: &Context) {
        let focused = ctx.input(|input| {
            let mut windows = input.raw.viewports.iter();
            let focused = windows.find(|(_, info)| info.focused == Some(true));
            focused.map(|(id, _)| *id)
        });
        if let Some(id) = focused
            && id != self.current
            && self.app(id).is_some()
        {
            self.pass_reception(id);
        }
        #[cfg(target_os = "macos")]
        {
            // Системная панель инструментов есть только у главного окна.
            let has_bar = self.app(self.current).and_then(|app| {
                let native = app.native.as_ref()?;
                Some(native.toolbar_visible())
            });
            self.main.has_system_bar = has_bar.unwrap_or(false);
        }
    }

    fn pass_reception(&mut self, id: ViewportId) {
        let reception = self.app(self.current).map(App::leave_reception);
        self.current = id;
        if let (Some(reception), Some(app)) = (reception, self.app(id)) {
            app.take_reception(reception);
        }
    }

    /// Держит канал, пока он нужен, и раздаёт запросы агентов вкладкам.
    fn serve_agents(&mut self, ctx: &Context) {
        let is_needed = self.all().any(|(_, app)| app.agents.is_needed());
        let kept = match self.main.folder.clone() {
            Some(folder) => self.main.shared.link.keep(ctx, &folder, is_needed),
            None => Ok(()),
        };
        if let Err(error) = kept {
            self.all_mut().for_each(|(_, app)| app.agents.close_all());
            self.main.lose_agents(&error);
            return;
        }
        for incoming in self.main.shared.link.arrived() {
            self.serve_agent(incoming);
        }
    }

    fn serve_agent(&mut self, incoming: Incoming) {
        let order = match incoming.ask.request() {
            Ok(order) => order,
            Err(failure) => return incoming.caller.answer(Err(failure)),
        };
        if let Order::Tabs(_) = order {
            let tabs = self.all().flat_map(|(_, app)| app.tabs_for_agents());
            let result = TabsResult {
                tabs: tabs.collect(),
                note: None,
            };
            return incoming.caller.answer(Ok(Response::Tabs(result)));
        }
        let number = order.path().and_then(tab_of);
        let found = self.all_mut().find_map(|(id, app)| {
            let tab = app.find_for_agent(number?)?;
            Some((id, tab))
        });
        let Some((window, tab)) = found else {
            return incoming.caller.answer(Err(closed_tab()));
        };
        let link = &self.main.shared.link;
        if let Order::Propose(request) = &order
            && let Some(known) = repeated(link, tab, request)
        {
            return incoming.caller.answer(known);
        }
        let launch = link.launch();
        if let Some(app) = self.app(window) {
            app.serve_agent(tab, order, incoming, launch);
        }
    }

    /// Рассказывает каждому окну об остальных.
    fn introduce(&mut self) {
        if self.others.is_empty() {
            self.main.neighbours.clear();
            return;
        }
        let cards: Vec<Neighbour> = self.all().map(|(id, app)| app.card(id)).collect();
        for (id, app) in self.all_mut() {
            let rest = cards.iter().filter(|card| card.id != id);
            app.neighbours = rest.cloned().collect();
        }
    }

    /// Тему и язык, выбранные в одном окне, получают все.
    fn follow(&mut self, id: ViewportId) {
        let Some(look) = self.app(id).map(|app| app.look()) else {
            return;
        };
        if look != self.look {
            self.look = look;
            self.all_mut().for_each(|(_, app)| app.set_look(look));
        }
    }

    fn open(&mut self) -> ViewportId {
        self.opened += 1;
        let id = ViewportId::from_hash_of(("window", self.opened));
        let app = self.main.sibling(self.opened);
        self.others.push(Other { id, app });
        id
    }

    fn run_errands(&mut self, ctx: &Context) {
        let mut errands = Vec::new();
        for (id, app) in self.all_mut() {
            errands.extend(app.errands.drain(..).map(|errand| (id, errand)));
        }
        for (from, errand) in errands {
            match errand {
                Errand::Open => {
                    self.open();
                }
                Errand::Move(tab, to) => self.move_tab(ctx, from, tab, to),
                Errand::Reveal(path, place) => self.reveal(ctx, path, place),
                Errand::Quit => self.is_quitting = true,
            }
            ctx.request_repaint();
        }
    }

    fn move_tab(&mut self, ctx: &Context, from: ViewportId, tab: TabId, to: Option<ViewportId>) {
        // Окно могли закрыть в этом же кадре.
        if to.is_some_and(|to| to == from || self.app(to).is_none()) {
            return;
        }
        let Some(source) = self.app(from) else {
            return;
        };
        let Some(moving) = source.release(tab) else {
            return;
        };
        // Опустевшее окно больше не нужно.
        source.can_quit |= source.window().tabs().is_empty();
        let to = to.unwrap_or_else(|| self.open());
        if let Some(app) = self.app(to) {
            app.take_in(moving);
        }
        ctx.send_viewport_cmd_to(to, ViewportCommand::Focus);
    }

    fn reveal(&mut self, ctx: &Context, path: PathBuf, place: Option<String>) {
        let found = self.all_mut().find_map(|(id, app)| {
            let tab = app.window().find(&path)?;
            app.reveal(tab, path.clone(), place.clone());
            Some(id)
        });
        if let Some(id) = found {
            ctx.send_viewport_cmd_to(id, ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd_to(id, ViewportCommand::Focus);
        }
    }

    /// Окна спрашивают о правках по одному и остаются на экране, пока не
    /// ответят все: отказ в последнем не должен стоить остальных окон.
    fn keep_quitting(&mut self, ctx: &Context) {
        if let Some(id) = self.asked.take()
            && let Some(app) = self.app(id)
            && !app.can_quit
        {
            if app.is_deciding() {
                self.asked = Some(id);
                return;
            }
            // Пользователь передумал.
            self.is_quitting = false;
            self.all_mut().for_each(|(_, app)| app.can_quit = false);
            return;
        }
        // Пока отвечало другое окно, в этом могли появиться новые правки.
        let is_left = |app: &App| !app.can_quit || app.has_unsaved();
        let next = self.all_mut().find(|(_, app)| is_left(app));
        if let Some((id, app)) = next {
            app.can_quit = false;
            app.wants_leave = true;
            self.asked = Some(id);
            ctx.send_viewport_cmd_to(id, ViewportCommand::Focus);
        } else {
            self.others.clear();
            self.main.neighbours.clear();
            ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Close);
        }
        ctx.request_repaint();
    }

    fn remove_closed(&mut self, ctx: &Context) {
        if self.main.can_quit && !self.others.is_empty() {
            self.replace_main(ctx);
        }
        if self.others.iter().any(|other| other.app.can_quit) {
            if self.app(self.current).is_some_and(|app| app.can_quit) {
                self.pass_reception(ViewportId::ROOT);
            }
            self.others.retain(|other| !other.app.can_quit);
            ctx.request_repaint();
        }
    }

    /// Главное окно закрыли, другое занимает его место вместе с размером и
    /// положением на экране.
    fn replace_main(&mut self, ctx: &Context) {
        let mut open = self.others.iter();
        let current = open.position(|other| other.id == self.current && !other.app.can_quit);
        let mut open = self.others.iter();
        let Some(index) = current.or_else(|| open.position(|other| !other.app.can_quit)) else {
            // Остальные закрываются вместе с главным.
            self.others.clear();
            self.main.neighbours.clear();
            ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Close);
            return;
        };
        self.pass_reception(ViewportId::ROOT);
        let Other { id, mut app } = self.others.remove(index);
        swap(&mut self.main.shared, &mut app.shared);
        app.take_reception(self.main.leave_reception());
        app.move_to_main();
        self.main = app;
        let info = ctx.input(|input| input.raw.viewports.get(&id).cloned());
        for command in info.iter().flat_map(geometry) {
            ctx.send_viewport_cmd_to(ViewportId::ROOT, command);
        }
        ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Focus);
        ctx.request_repaint();
    }
}

/// Команды, которые ставят окно на место описанного. Wayland положения не
/// сообщает, тогда меняется только размер.
fn geometry(info: &ViewportInfo) -> Vec<ViewportCommand> {
    if info.maximized == Some(true) {
        return vec![ViewportCommand::Maximized(true)];
    }
    let mut commands = vec![ViewportCommand::Maximized(false)];
    if let Some(inner) = info.inner_rect {
        commands.push(ViewportCommand::InnerSize(inner.size()));
    }
    if let Some(outer) = info.outer_rect {
        commands.push(ViewportCommand::OuterPosition(outer.min));
    }
    commands
}

#[cfg(test)]
mod approval;
