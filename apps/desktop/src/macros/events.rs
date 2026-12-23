//! События документа: разрешение для кода, который запускается сам, наблюдение
//! за правками и действия окна, которые ждут ответа обработчика.

use std::sync::Arc;
use std::time::Duration;

use egui::{Align, Context, Layout, Panel as Side, Ui};
use ro_automation::{Handlers, Occasion, Watch};
use ro_i18n::tr;
use ro_shell::{Panel, Tab, TabId};
use ro_view_kit::{Icon, Kit, icon_button};

use super::Macros;
use super::running::{Task, Trust, Work};
use crate::app::App;
use crate::request::Request;
use crate::views::View;

/// Что окно сделает, когда код ответит на событие.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum After {
    /// Код только узнаёт о том, что уже случилось.
    Nothing,
    Save(TabId),
    /// Спросить место для копии.
    Place(TabId),
    Print,
    Close(TabId),
    Quit,
    /// Начать правку выделенной ячейки.
    Enter(TabId),
}

/// Что окно знает о коде одной вкладки.
pub(super) struct Known {
    tab: TabId,
    handlers: Handlers,
    /// `None`, пока код не разрешён или это не книга.
    watch: Option<Watch>,
    /// Полосу с предложением закрыли.
    is_dismissed: bool,
    /// Код уже согласился с закрытием.
    may_close: bool,
    /// Обработчик правок остановился с ошибкой. До правки кода его не зовут.
    is_silent: bool,
}

#[derive(Default)]
pub(super) struct Events(Vec<Known>);

impl Events {
    /// Сведения о вкладке, собранные по нынешнему коду.
    fn known(&mut self, tab: &Tab) -> Option<&mut Known> {
        let id = tab.id();
        let at = self.0.iter().position(|own| own.tab == id);
        let Some(project) = tab.document.macros() else {
            self.0.retain(|own| own.tab != id);
            return None;
        };
        let at = match at {
            Some(at) if self.0[at].handlers.is_of(project) => at,
            Some(at) => {
                self.0[at].handlers = Handlers::of(&tab.document)?;
                self.0[at].is_silent = false;
                at
            }
            None => {
                self.0.push(Known {
                    tab: id,
                    handlers: Handlers::of(&tab.document)?,
                    watch: None,
                    is_dismissed: false,
                    may_close: false,
                    is_silent: false,
                });
                self.0.len() - 1
            }
        };
        self.0.get_mut(at)
    }

    fn of(&mut self, tab: TabId) -> Option<&mut Known> {
        self.0.iter_mut().find(|own| own.tab == tab)
    }

    pub fn forget(&mut self, tab: TabId) {
        self.0.retain(|own| own.tab != tab);
    }

    pub fn release(&mut self, tab: TabId) -> Option<Known> {
        let at = self.0.iter().position(|own| own.tab == tab)?;
        Some(self.0.swap_remove(at))
    }

    pub fn accept(&mut self, tab: TabId, known: Known) {
        self.0.push(Known { tab, ..known });
    }
}

/// Работает ли код этой вкладки сам.
fn is_on(trust: &Trust, tab: &Tab) -> bool {
    let project = tab.document.macros();
    tab.document.read_only().is_none() && project.is_some_and(|own| trust.has(tab.id(), own))
}

impl Macros {
    /// Изменения, которые уже есть в документе, событий не вызовут: их внёс не
    /// человек, а ИИ, агент или сам макрос.
    pub fn overlook(&mut self, tab: TabId) {
        if let Some(own) = self.events.of(tab) {
            own.watch = None;
        }
    }

    /// Закрытие отменили: в следующий раз код спросят снова.
    pub fn keep_open(&mut self) {
        for own in &mut self.events.0 {
            own.may_close = false;
        }
    }

    pub(super) fn may_close(&mut self, tab: TabId) {
        if let Some(own) = self.events.of(tab) {
            own.may_close = true;
        }
    }

    pub(super) fn silence(&mut self, tab: TabId) {
        if let Some(own) = self.events.of(tab) {
            own.is_silent = true;
        }
    }

    /// Ждёт ли код двойного щелчка по показанному листу.
    pub fn hears_double_click(&mut self, tab: &Tab) -> bool {
        let ro_documents::OpenDocument::Sheets(own) = &tab.document else {
            return false;
        };
        let key = own.session.selection().key();
        let occasion = Occasion::DoubleClicked(key.sheet, key.cell);
        is_on(&self.trust, tab)
            && self
                .events
                .known(tab)
                .is_some_and(|own| own.handlers.heard(&tab.document, &occasion).is_some())
    }

    /// Полоса над документом, код которого хочет запускаться сам. Без ответа
    /// ничего не запускается.
    pub fn offer(&mut self, ui: &mut Ui, kit: &Kit, tab: &Tab, output: &mut Vec<Request>) -> bool {
        let language = kit.language;
        let mut shows_code = false;
        ui.horizontal_wrapped(|ui| {
            ui.set_min_height(34.0);
            ui.label(language.pick(
                "В документе есть макросы, которые запускаются сами. Пока они выключены. Включайте, только если доверяете автору.",
                "This document has macros that run by themselves. They are off for now. Turn them on only if you trust the author.",
            ));
            if ui
                .button(language.pick("Включить макросы", "Turn on macros"))
                .clicked()
            {
                output.push(Request::AllowMacros(tab.id()));
            }
            shows_code = ui
                .button(language.pick("Посмотреть код", "View the code"))
                .clicked();
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let title = language.pick("Оставить выключенными", "Keep them off");
                if icon_button(ui, Icon::Close, title, true).clicked()
                    && let Some(own) = self.events.of(tab.id())
                {
                    own.is_dismissed = true;
                }
            });
        });
        shows_code
    }

    /// Нужна ли полоса.
    pub fn has_offer(&mut self, tab: &Tab) -> bool {
        let is_whole = |own: &Arc<ro_macros::Project>| {
            !own.is_damaged && own.modules.iter().all(|own| !own.is_damaged)
        };
        tab.document.read_only().is_none()
            && tab.document.macros().is_some_and(is_whole)
            && !is_on(&self.trust, tab)
            && self
                .events
                .known(tab)
                .is_some_and(|own| !own.is_dismissed && !own.handlers.is_empty())
    }
}

impl App {
    pub(crate) fn events_bar(&mut self, ui: &mut Ui, output: &mut Vec<Request>) {
        let Some(tab) = self.window.active() else {
            return;
        };
        if !self.macros.has_offer(tab) {
            return;
        }
        let kit = &self.shared.kit;
        let frame = egui::Frame::new()
            .fill(kit.colors.raised)
            .inner_margin(egui::Margin::symmetric(8, 3));
        let shown = Side::top("macros-offer").frame(frame).show(ui, |ui| {
            crate::landmarks::Region::OFFER.mark(ui, kit.language);
            self.macros.offer(ui, kit, tab, output)
        });
        if shown.inner && !self.window.panels.shows(Panel::Macros) {
            self.window.panels.toggle(Panel::Macros);
        }
    }

    /// Человек разрешил коду вкладки запускаться самому. Обработчики открытия
    /// срабатывают сейчас: раньше им работать не дали.
    pub(crate) fn allow_macros(&mut self, ctx: &Context, id: TabId) {
        let Some(tab) = self.window.tab(id) else {
            return;
        };
        let Some(project) = tab.document.macros() else {
            return;
        };
        self.macros.trust.add(id, project);
        let occasion = match tab.home() {
            Some(_) => Occasion::Open,
            None => Occasion::New,
        };
        self.announce(ctx, id, occasion, After::Nothing);
        self.wants_focus = true;
    }

    /// Сообщает коду, что сейчас произойдёт. `true` — код работает, и окно
    /// продолжит действие после его ответа.
    pub(crate) fn announce(
        &mut self,
        ctx: &Context,
        id: TabId,
        occasion: Occasion,
        after: After,
    ) -> bool {
        let Some(tab) = self.window.tab(id) else {
            return false;
        };
        if self.macros.is_running() || !is_on(&self.macros.trust, tab) {
            return false;
        }
        let Some(known) = self.macros.events.known(tab) else {
            return false;
        };
        if occasion == Occasion::Close && known.may_close {
            return false;
        }
        let Some(name) = known.handlers.heard(&tab.document, &occasion) else {
            return false;
        };
        // Правка могла войти в документ в этом же кадре: о ней код узнаёт
        // первой.
        let mut all = known.fresh(tab);
        all.push(occasion);
        self.start(ctx, answer(id, name, all, after));
        true
    }

    /// Замечает правки и выделение активной книги.
    pub(crate) fn watch_events(&mut self, ctx: &Context) {
        let Some(tab) = self.window.active() else {
            return;
        };
        let id = tab.id();
        if !is_on(&self.macros.trust, tab) {
            return self.macros.overlook(id);
        }
        let Some(known) = self.macros.events.known(tab) else {
            return;
        };
        if known.watch.is_none() {
            known.watch = Watch::start(&tab.document);
            return;
        }
        if self.question.is_some()
            || self.macros.running.is_some()
            || self.views.get(&id).is_some_and(View::is_entering)
        {
            return;
        }
        // Выделение ещё тянут, или за первым щелчком придёт второй.
        let delay = ctx.options(|own| own.input_options.max_double_click_delay);
        let wait = ctx.input(|input| match input.pointer.any_down() {
            true => delay,
            false => delay - f64::from(input.pointer.time_since_last_click()),
        });
        if wait > 0.0 {
            return ctx.request_repaint_after(Duration::from_secs_f64(wait + 0.01));
        }
        let Some(known) = self.macros.events.of(id) else {
            return;
        };
        let all = known.fresh(tab);
        let mut names = all
            .iter()
            .filter_map(|own| known.handlers.heard(&tab.document, own));
        if let Some(name) = names.next() {
            drop(names);
            self.start(ctx, answer(id, name, all, After::Nothing));
        }
    }

    /// Продолжает действие, которое ждало ответа кода.
    pub(crate) fn go_on(&mut self, ctx: &Context, after: After, name: &str, is_refused: bool) {
        if is_refused {
            if !matches!(after, After::Nothing | After::Enter(_)) {
                self.keep_open();
                let text = tr!(
                    self.window.language,
                    "Действие отменил макрос {name}.",
                    "Macro {name} cancelled the action."
                );
                self.say(ctx, text);
            }
            return;
        }
        match after {
            After::Nothing => {}
            After::Save(id) => self.write_in_place(id),
            After::Place(id) => self.choose_place(id),
            After::Print => self.start_printing(),
            After::Close(id) => self.close(ctx, id),
            After::Quit => {
                if self.may_quit(ctx) {
                    self.quit(ctx);
                }
            }
            After::Enter(id) => {
                let language = self.window.language;
                if let (Some(view), Some(tab)) = (self.views.get_mut(&id), self.window.tab_mut(id))
                    && let Err(reason) = view.enter(&mut tab.document, language)
                {
                    self.complain(&reason);
                }
            }
        }
    }
}

impl Known {
    /// Правки, о которых код ещё не знает и хочет знать.
    fn fresh(&mut self, tab: &Tab) -> Vec<Occasion> {
        let watch = self.watch.as_mut();
        let mut all = watch.map_or_else(Vec::new, |own| own.notice(&tab.document));
        all.retain(|own| !self.is_silent && self.handlers.heard(&tab.document, own).is_some());
        all
    }
}

fn answer(tab: TabId, name: String, occasions: Vec<Occasion>, after: After) -> Task {
    Task {
        tab,
        name,
        work: Work::Answer(occasions),
        is_stepped: false,
        after: Some(after),
    }
}
