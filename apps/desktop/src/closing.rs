//! Закрытие вкладок и программы. Правки, начатая ячейка и недописанный текст не
//! пропадают без вопроса.

use egui::{Context, ViewportCommand};
use ro_automation::Occasion;
use ro_documents::OpenDocument;
use ro_i18n::tr;
use ro_shell::TabId;

use crate::app::App;
use crate::dialogs::Question;
use crate::macros::After;
use crate::views::View;

impl App {
    /// Закрывает вкладку или спрашивает о правках.
    pub(crate) fn close(&mut self, ctx: &Context, id: TabId) {
        if !self.settle(id) {
            return;
        }
        if let Some(line) = self.unfinished(id) {
            self.window.activate(id);
            return self.ask(ctx, Question::Unfinished(Some(id), vec![line]));
        }
        if self.announce(ctx, id, Occasion::Close, After::Close(id)) {
            return;
        }
        let Some(tab) = self.window.tab(id) else {
            return;
        };
        if tab.document.is_dirty() {
            self.window.activate(id);
            self.ask(ctx, Question::Close(id));
        } else {
            self.forget(id);
        }
    }

    /// Закрывает вкладку вместе с правками и черновиком.
    pub(crate) fn forget(&mut self, id: TabId) {
        let was_active = self.window.active_id() == Some(id);
        let Some(mut tab) = self.window.close(id) else {
            return;
        };
        self.inspector.forget(tab.document.id());
        if let Some(recovery) = &self.recovery {
            recovery.forget(&mut tab);
        }
        self.views.remove(&id);
        self.assistant.forget(id);
        self.agents.forget(id);
        self.coediting.forget(id);
        self.macros.forget(id);
        self.closing.retain(|other| *other != id);
        self.recognized.retain(|(target, ..)| target.tab != id);
        #[cfg(target_os = "macos")]
        if self.native.is_some() && self.window.tabs().is_empty() {
            drop(tab);
            ro_macos::release_unused_memory();
        }
        // Закрытие соседней вкладки не прерывает набор в поле этой.
        match was_active {
            true => self.wants_focus = true,
            false => self.offers_focus = true,
        }
    }

    /// Сохраняет следующий документ из очереди закрытия.
    pub(crate) fn save_next(&mut self, ctx: &Context) {
        while let Some(id) = self.closing.first().copied() {
            let tab = self.window.tab(id);
            if tab.is_some_and(|tab| tab.document.is_dirty()) {
                self.window.activate(id);
                self.save(ctx, id, true);
                return;
            }
            // Документ успели записать, пока окно ждало ответа.
            self.closing.remove(0);
            self.close(ctx, id);
            if self.window.tab(id).is_some() {
                return self.keep_open();
            }
        }
        if self.is_quitting {
            // Пока документы записывались, могли появиться новые правки.
            match self.may_quit(ctx) {
                true => self.quit(ctx),
                false => self.is_quitting = false,
            }
        }
    }

    /// Пользователь передумал закрывать документы.
    pub(crate) fn keep_open(&mut self) {
        self.macros.keep_open();
        self.closing.clear();
        self.is_quitting = false;
    }

    pub(crate) fn quit(&mut self, ctx: &Context) {
        self.can_quit = true;
        // Одно из нескольких окон убирают вместе с его вкладками, программа
        // работает дальше.
        if self.neighbours.is_empty() {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }

    /// Есть ли в окне правки или начатый ввод, которых нет в файлах.
    pub(crate) fn has_unsaved(&self) -> bool {
        let mut tabs = self.window.tabs().iter();
        self.window.has_unsaved()
            || self.views.values().any(View::is_entering)
            || tabs.any(|tab| self.unfinished(tab.id()).is_some())
    }

    /// Не даёт окну закрыться, пока есть несохранённые документы.
    pub(crate) fn watch_closing(&mut self, ctx: &Context) {
        let is_asked = ctx.input(|input| input.viewport().close_requested());
        if !is_asked || self.can_quit {
            return;
        }
        let is_free =
            match self.question.is_some() || self.present.is_some() || self.macros.is_running() {
                // Сначала ответ на вопрос или конец показа, но набранное не пропадёт.
                true => !self.has_unsaved(),
                false => !self.quit_waits_for_field(ctx) && self.may_quit(ctx),
            };
        if !is_free && self.present.is_some() {
            self.quit_later();
        }
        // Закрытие главного окна системой закрыло бы и остальные.
        let is_alone = self.neighbours.is_empty();
        self.can_quit |= is_free && !is_alone;
        if !is_free || !is_alone {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
        }
    }

    /// Записывает начатую ячейку вкладки. `false` — в ячейке ошибка, и окно
    /// показывает её: уйти, не исправив и не отменив ввод, значило бы потерять
    /// набранное.
    pub(crate) fn settle(&mut self, id: TabId) -> bool {
        let language = self.window.language;
        let (Some(view), Some(tab)) = (self.views.get_mut(&id), self.window.tab_mut(id)) else {
            return true;
        };
        let Err(reason) = view.settle(&mut tab.document, language) else {
            return true;
        };
        self.window.activate(id);
        self.wants_focus = false;
        self.complain(&reason);
        false
    }

    /// Что набрано, но не может войти в документ: неразобранная запись формулы
    /// Word, исправленные слова распознанного текста, сноска или примечание в
    /// поле панели.
    pub(crate) fn unfinished(&self, id: TabId) -> Option<String> {
        let language = self.window.language;
        let tab = self.window.tab(id)?;
        let what = match &tab.document {
            _ if self.macros.has_refused(id) => language.pick(
                "код макроса, который не удалось записать",
                "macro code that could not be stored",
            ),
            OpenDocument::Writer(opened) if self.inspector.is_unfinished(&opened.session) => {
                language.pick("недописанная формула", "an unfinished equation")
            }
            document if self.inspector.has_note(document.id()) => {
                language.pick("набранная сноска", "a typed note")
            }
            document if self.inspector.has_comment(document.id()) => {
                language.pick("набранное примечание", "a typed comment")
            }
            OpenDocument::Pdf(_) if self.views.get(&id).is_some_and(View::has_corrections) => {
                language.pick(
                    "исправленный распознанный текст",
                    "corrected recognized text",
                )
            }
            _ => return None,
        };
        Some(tr!(language, "«{}»: {what}", "“{}”: {what}", tab.name))
    }

    /// Можно ли закрывать программу. Если нет, окно показывает вопрос или
    /// ячейку с ошибкой.
    pub(crate) fn may_quit(&mut self, ctx: &Context) -> bool {
        let ids: Vec<TabId> = self.window.tabs().iter().map(ro_shell::Tab::id).collect();
        if !ids.iter().all(|id| self.settle(*id)) {
            return false;
        }
        let left: Vec<_> = ids
            .iter()
            .filter_map(|id| Some((*id, self.unfinished(*id)?)))
            .collect();
        if let Some((first, _)) = left.first() {
            self.window.activate(*first);
            let lines = left.into_iter().map(|(_, line)| line).collect();
            self.ask(ctx, Question::Unfinished(None, lines));
            return false;
        }
        // Код каждого документа может отказаться от закрытия или что-то в нём
        // поменять, поэтому о сохранении спрашивают после.
        let mut all = ids.into_iter();
        if all.any(|id| self.announce(ctx, id, Occasion::Close, After::Quit)) {
            return false;
        }
        if self.window.has_unsaved() {
            self.ask(ctx, Question::Quit);
            return false;
        }
        true
    }

    /// Пользователь согласился потерять то, что не вошло в документ.
    pub(crate) fn abandon(&mut self, id: TabId) {
        if let Some(tab) = self.window.tab(id) {
            self.inspector.forget(tab.document.id());
        }
        if let Some(view) = self.views.get_mut(&id).and_then(View::pdf_mut) {
            view.review = None;
        }
        self.macros.forget(id);
        self.recognized.retain(|(target, ..)| target.tab != id);
    }
}
