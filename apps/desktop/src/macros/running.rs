//! Запуск макроса: разрешение, работа в фоне и итог.

use std::sync::Arc;
use std::time::Duration;

use egui::Context;
use ro_automation::{Errand, Occasion, Outcome, Paused, Stopped};
use ro_basic::Program;
use ro_i18n::{Localize, Phrase, tr};
use ro_macros::Project;
use ro_session::Author;
use ro_shell::TabId;
use ro_view_kit::Kit;

use super::debugger::{Debugger, Deed, Scene};
use super::desk::{Ask, Go, Line, connect};
use super::events::After;
use super::live::Live;
use super::stops::Stops;
use super::windows::{self, Choice};
use crate::app::App;
use crate::dialogs::Question;
use crate::jobs::Report;

/// Через столько секунд появляется окно ожидания.
const PATIENCE: f64 = 0.4;
const TITLE: Phrase = Phrase::new("Макрос", "Macro");

/// Процедура, которую просят запустить.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Launch {
    pub tab: TabId,
    pub module: String,
    pub procedure: String,
    /// Остановиться на первой же строке.
    pub is_stepped: bool,
}

impl Launch {
    pub(crate) fn name(&self) -> String {
        format!("{}.{}", self.module, self.procedure)
    }
}

impl From<Launch> for Task {
    fn from(own: Launch) -> Self {
        Self {
            tab: own.tab,
            name: own.name(),
            work: Work::Procedure(own.module, own.procedure),
            is_stepped: own.is_stepped,
            after: None,
        }
    }
}

/// Что выполняет код вкладки.
pub(super) struct Task {
    pub tab: TabId,
    /// Имя процедуры для окон и сообщений.
    pub name: String,
    pub work: Work,
    pub is_stepped: bool,
    /// Что сделает окно потом. `None` — процедуру запустил человек.
    pub after: Option<After>,
}

pub(super) enum Work {
    /// Модуль и процедура.
    Procedure(String, String),
    /// Ответ на события.
    Answer(Vec<Occasion>),
}

/// Почему макрос не дал правок.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failed {
    /// Документ не готов к запуску: он только для чтения или проект повреждён.
    Refused(String),
    Stopped(Stopped),
}

/// Работающий макрос.
pub(super) struct Running {
    tab: TabId,
    name: String,
    after: Option<After>,
    /// Показывал ли макрос свои окна. Пока нет, набранное ждёт его конца.
    is_seen: bool,
    /// Клавиатура была у документа.
    was_in_document: bool,
    line: Line,
    /// Время кадра, в котором начали.
    since: f64,
    /// Набранное в `InputBox`.
    typed: Option<String>,
    debugger: Debugger,
    /// Открытые формы.
    live: Live,
    /// Остановка, которую видит пользователь.
    paused: Option<Arc<Paused>>,
    /// Код, с которым макрос запущен.
    project: Arc<Project>,
}

impl Running {
    pub fn is_quiet(&self) -> bool {
        !self.is_seen
    }

    /// Показывает окно отладки и меняет точки останова.
    fn debug(
        &mut self,
        ctx: &Context,
        kit: &Kit,
        paused: &Arc<Paused>,
        stops: &mut Stops,
    ) -> Option<Choice> {
        let tab = self.tab;
        let marked = |module: &str| stops.of(tab, module);
        let (printed, _) = self.line.printed();
        let scene = Scene {
            name: &self.name,
            project: &self.project,
            stops: &marked,
            printed: &printed,
        };
        let (module, line) = match self.debugger.show(ctx, kit, paused, &scene)? {
            Deed::Choose(choice) => return Some(choice),
            Deed::Mark(module, line) => (module, line),
        };
        let own = self.project.module(&module)?;
        let lines = Program::lines(&own.code, &self.project.constants).ok();
        stops.toggle(tab, &module, line, lines.as_ref());
        self.line.set_marks(stops.all(tab));
        ctx.request_repaint();
        None
    }
}

/// Проекты, которым разрешили работать, вместе с их прежними видами: отмена
/// возвращает к ним. До закрытия вкладки.
#[derive(Default)]
pub(super) struct Trust(Vec<(TabId, Arc<Project>)>);

impl Trust {
    pub fn has(&self, tab: TabId, project: &Arc<Project>) -> bool {
        let mut all = self.0.iter();
        all.any(|(id, known)| *id == tab && Arc::ptr_eq(known, project))
    }

    pub fn add(&mut self, tab: TabId, project: &Arc<Project>) {
        if !self.has(tab, project) {
            self.0.push((tab, Arc::clone(project)));
        }
    }

    /// Правка человека не отнимает разрешения. Проект, который он начал сам,
    /// разрешён сразу.
    pub fn inherit(&mut self, tab: TabId, before: Option<&Arc<Project>>, after: &Arc<Project>) {
        if before.is_none_or(|before| self.has(tab, before)) {
            self.add(tab, after);
        }
    }

    pub fn forget(&mut self, tab: TabId) {
        self.0.retain(|(id, _)| *id != tab);
    }

    /// Разрешения уходят вместе с вкладкой в другое окно.
    pub fn release(&mut self, tab: TabId) -> Vec<Arc<Project>> {
        let own = self.0.extract_if(.., |(id, _)| *id == tab);
        own.map(|(_, project)| project).collect()
    }
}

impl App {
    /// Просит запустить макрос. Первый запуск проекта подтверждает человек.
    pub(crate) fn ask_to_run(&mut self, ctx: &Context, launch: Launch) {
        if self.macros.running.is_some() {
            return;
        }
        let tab = self.window.tab(launch.tab);
        let Some(project) = tab.and_then(|tab| tab.document.macros()) else {
            return;
        };
        if self.macros.has_refused(launch.tab) {
            let reason = self.window.language.pick(
                "В коде есть правка, которую документ не принял. Исправьте её перед запуском",
                "The code has a change the document did not accept. Fix it before running",
            );
            return self.complain(reason);
        }
        match self.macros.trust.has(launch.tab, project) {
            true => self.start(ctx, launch.into()),
            false => self.ask(ctx, Question::RunMacro(launch)),
        }
    }

    /// Разрешение получено.
    pub(crate) fn trust_and_run(&mut self, ctx: &Context, launch: Launch) {
        let tab = self.window.tab(launch.tab);
        if let Some(project) = tab.and_then(|tab| tab.document.macros()) {
            self.macros.trust.add(launch.tab, project);
            self.start(ctx, launch.into());
        }
    }

    pub(super) fn start(&mut self, ctx: &Context, task: Task) {
        let language = self.window.language;
        let Some(tab) = self.window.tab(task.tab) else {
            return;
        };
        let Some(project) = tab.document.macros().cloned() else {
            return;
        };
        let go = match task.is_stepped {
            true => Go::Into,
            false => Go::Run,
        };
        let marks = self.macros.stops.all(task.tab);
        let (line, mut desk) = connect(ctx, ro_host::utc_offset_minutes(), go, marks);
        let (document, name) = (tab.document.clone(), tab.name.clone());
        let (stop, work) = (line.stop_flag(), task.work);
        let focused = ctx.memory(|memory| memory.focused());
        self.macros.running = Some(Running {
            tab: task.tab,
            name: task.name,
            is_seen: task.after.is_none(),
            after: task.after,
            was_in_document: focused.is_some() && focused == self.document,
            line,
            since: ctx.input(|input| input.time),
            typed: None,
            debugger: Debugger::default(),
            live: Live::default(),
            paused: None,
            project,
        });
        self.jobs.start(TITLE, None, move || {
            let errand = match work {
                Work::Procedure(module, procedure) => {
                    Errand::new(&document, name, (&module, &procedure), language)
                }
                Work::Answer(all) => Errand::respond(&document, name, all, language),
            };
            let done = errand.map_err(|error| Failed::Refused(error.localize(language)));
            let done = done.and_then(|own| own.run(&mut desk, stop).map_err(Failed::Stopped));
            Report::Ran(Box::new(done))
        });
        ctx.request_repaint();
    }

    /// Окна работающего макроса.
    pub(crate) fn show_macro(&mut self, ctx: &Context) {
        let Some(running) = &mut self.macros.running else {
            return;
        };
        let kit = &self.shared.kit;
        let name = running.name.clone();
        let passed = ctx.input(|input| input.time) - running.since;
        let ask = running.line.ask();
        let has_forms = running.live.update(running.line.forms());
        running.is_seen |= has_forms || ask.is_some() || passed > PATIENCE;
        if has_forms {
            // Пока человек думает над формой, макрос не работает.
            if !running.live.is_busy() && ask.is_none() {
                running.since = ctx.input(|input| input.time);
            }
            let is_waiting = running.live.is_busy() && ask.is_none() && passed > PATIENCE;
            let done = running
                .live
                .show(ctx, kit, &name, is_waiting, ask.is_some());
            running.line.send(done.deeds);
            if done.is_stopped {
                return running.line.stop();
            }
        }
        let choice = match ask {
            Some(Ask::Paused(paused)) => {
                running.paused = Some(Arc::clone(&paused));
                running.debug(ctx, kit, &paused, &mut self.macros.stops)
            }
            Some(ask) => {
                running.paused = None;
                windows::ask(ctx, kit, &name, &ask, &mut running.typed)
            }
            // Шаг занимает мгновение: окно отладки не должно мигать.
            None if passed < PATIENCE
                && let Some(paused) = running.paused.clone() =>
            {
                running.debug(ctx, kit, &paused, &mut self.macros.stops);
                ctx.request_repaint_after(Duration::from_secs_f64(PATIENCE - passed + 0.01));
                None
            }
            // Работу видно по самой форме.
            None if has_forms => {
                running.paused = None;
                None
            }
            None => {
                running.paused = None;
                let is_visible = passed > PATIENCE;
                if !is_visible {
                    let left = Duration::from_secs_f64((PATIENCE - passed).clamp(0.01, PATIENCE));
                    ctx.request_repaint_after(left);
                }
                let is_stopping = running.line.is_stopping();
                let stops = windows::wait(ctx, kit.language, &name, is_visible, is_stopping);
                stops.then_some(Choice::Stop)
            }
        };
        let Some(choice) = choice else {
            return;
        };
        match choice {
            Choice::Reply(reply) => running.line.reply(reply),
            Choice::Stop => running.line.stop(),
        }
        running.typed = None;
        running.since = ctx.input(|input| input.time);
        // Следующее окно начинает со своей кнопки.
        ctx.memory_mut(|memory| {
            if let Some(id) = memory.focused() {
                memory.surrender_focus(id);
            }
        });
        ctx.request_repaint();
    }

    /// Правки макроса входят в документ одним шагом отмены.
    pub(crate) fn macro_done(&mut self, ctx: &Context, done: Result<Outcome, Failed>) {
        let Some(running) = self.macros.running.take() else {
            return;
        };
        let (tab_id, name) = (running.tab, running.name);
        self.macros.keep_output(tab_id, running.line.printed());
        self.wants_focus |= running.is_seen || running.was_in_document;
        let is_refused = done.as_ref().is_ok_and(|own| own.is_refused);
        self.enter_changes(ctx, tab_id, &name, running.after, done);
        self.macros.overlook(tab_id);
        if let Some(after) = running.after {
            if matches!(after, After::Close(_) | After::Quit) {
                self.macros.may_close(tab_id);
            }
            self.go_on(ctx, after, &name, is_refused);
        }
    }

    /// Вносит правки в документ и говорит об итоге. Об удачном ответе на
    /// событие не говорит ничего: он случается на каждом шагу.
    fn enter_changes(
        &mut self,
        ctx: &Context,
        id: TabId,
        name: &str,
        after: Option<After>,
        done: Result<Outcome, Failed>,
    ) {
        let (language, is_answer) = (self.window.language, after.is_some());
        let Some(tab) = self.window.tab_mut(id) else {
            return;
        };
        let reason = match done.map(|own| own.plan) {
            Ok(None) if is_answer => return,
            Ok(None) => {
                let text = tr!(
                    language,
                    "Макрос {name} выполнен, документ не изменился.",
                    "Macro {name} finished, the document did not change."
                );
                return self.say(ctx, text);
            }
            Ok(Some(plan)) => match tab
                .document
                .act_as(Author::Macro, |document| plan.apply(document))
            {
                Ok(()) if is_answer => return,
                Ok(()) => {
                    let text = tr!(
                        language,
                        "Макрос {name} выполнен. Его правки отменяются одним шагом.",
                        "Macro {name} finished. Its changes can be undone in one step."
                    );
                    return self.say(ctx, text);
                }
                Err(error) => error.localize(language),
            },
            Err(Failed::Refused(reason)) => reason,
            Err(Failed::Stopped(own)) => {
                let place = match &own {
                    Stopped::Mistake { module, line, .. } => Some((module.clone(), *line)),
                    Stopped::Failure(own) => {
                        let place = own.location.as_ref();
                        place.map(|own| (own.module.clone(), own.line))
                    }
                    Stopped::Broken => None,
                };
                if let Some((module, line)) = place {
                    self.macros.point(module, line);
                }
                let reason = own.localize(language);
                tr!(
                    language,
                    "{reason}. Документ не изменён",
                    "{reason}. The document was not changed"
                )
            }
        };
        if after == Some(After::Nothing) {
            self.macros.silence(id);
            return self.complain(&tr!(
                language,
                "{name}: {reason}. На правки и выделение макросы не отвечают, пока код не изменят",
                "{name}: {reason}. Macros do not react to edits and selection until the code changes"
            ));
        }
        self.complain(&reason);
    }

    /// Макрос упал вместе со своим потоком: окно не должно ждать его дальше.
    pub(crate) fn macro_lost(&mut self, title: Phrase) {
        if title == TITLE {
            self.macros.running = None;
        }
    }
}
