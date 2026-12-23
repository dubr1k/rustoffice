//! Запись действий: начало, конец и готовый макрос в панели с кодом.

use egui::Context;
use ro_automation::{Recorder, Written};
use ro_i18n::{Localize, Phrase, tr};
use ro_shell::{Panel, TabId};

use super::{CodeEdit, Macros};
use crate::app::App;
use crate::jobs::Report;

const TITLE: Phrase = Phrase::new("Запись макроса", "Recording a macro");

impl Macros {
    pub fn is_recording(&self, tab: TabId) -> bool {
        self.recording.iter().any(|(id, _)| *id == tab)
    }
}

impl App {
    /// Начинает запись в активной вкладке или заканчивает идущую.
    pub(crate) fn record_macro(&mut self, ctx: &Context) {
        let Some(id) = self.window.active_id() else {
            return;
        };
        let known = self.macros.recording.iter().position(|(own, _)| *own == id);
        match known {
            Some(at) => {
                let (_, recorder) = self.macros.recording.remove(at);
                self.stop_recording(ctx, id, &recorder);
            }
            None => self.start_recording(ctx, id),
        }
    }

    fn start_recording(&mut self, ctx: &Context, id: TabId) {
        let language = self.window.language;
        let Some(tab) = self.window.tab_mut(id) else {
            return;
        };
        // Записать код всё равно будет некуда: лучше сказать об этом сразу.
        let refusal = match (tab.document.read_only(), tab.document.macros()) {
            (Some(own), _) => Some(own.localize(language)),
            (None, Some(own)) => own.check_editable().err().map(|own| own.localize(language)),
            (None, None) => None,
        };
        if let Some(reason) = refusal {
            return self.complain(&reason);
        }
        if let Some(recorder) = Recorder::start(&mut tab.document) {
            self.macros.recording.push((id, recorder));
            let text = language.pick(
                "Запись началась. Закончить её можно в строке состояния.",
                "Recording has started. Stop it in the status bar.",
            );
            self.say(ctx, text.to_owned());
        }
    }

    /// Код строится в фоне: для этого шаги повторяются на копии документа.
    fn stop_recording(&mut self, ctx: &Context, id: TabId, recorder: &Recorder) {
        let tab = self.window.tab(id);
        let recording = tab.and_then(|tab| recorder.finish(&tab.document));
        let Some(recording) = recording else {
            return self.nothing_recorded(ctx);
        };
        self.jobs.start(TITLE, None, move || {
            Report::Recorded(id, recording.write().map(Box::new))
        });
        ctx.request_repaint();
    }

    fn nothing_recorded(&mut self, ctx: &Context) {
        let text = self.window.language.pick(
            "Запись закончена. Документ не менялся, макроса нет.",
            "Recording has stopped. The document did not change, so there is no macro.",
        );
        self.say(ctx, text.to_owned());
    }

    /// Ставит готовый код в документ и показывает его.
    pub(crate) fn macro_recorded(&mut self, ctx: &Context, id: TabId, written: Option<&Written>) {
        let language = self.window.language;
        let Some(written) = written else {
            return self.complain(language.pick(
                "Не удалось повторить действия, поэтому макрос не записан",
                "The actions could not be replayed, so no macro was recorded",
            ));
        };
        if written.is_empty() {
            return self.nothing_recorded(ctx);
        }
        // Набранное в коде входит в документ раньше записанного.
        for typed in self.macros.drafts.ready(None, 0.0) {
            self.change_code(&typed);
        }
        if self.macros.has_refused(id) {
            // Замена модуля стёрла бы код, который человек ещё не исправил.
            return self.complain(language.pick(
                "В коде есть правка, которую документ не принял, поэтому макрос не записан",
                "The code has a change the document did not accept, so no macro was recorded",
            ));
        }
        let Some(tab) = self.window.tab(id) else {
            return;
        };
        let project = tab.document.macros().map(|own| &**own);
        let own = written.placed(project, language);
        self.change_code(&CodeEdit {
            tab: id,
            edit: own.edit,
            key: None,
        });
        let start = format!("Sub {}()", own.procedure);
        let tab = self.window.tab(id);
        let module = tab.and_then(|tab| tab.document.macros()?.module(&own.module));
        let line = module.and_then(|own| own.code.lines().position(|own| own == start));
        // Отказ документа уже показан.
        let Some(line) = line else {
            return;
        };
        if self.window.active_id() == Some(id) && !self.window.panels.shows(Panel::Macros) {
            self.window.panels.toggle(Panel::Macros);
        }
        self.macros.point(own.module, line + 1);
        let (name, skipped) = (own.procedure, own.skipped);
        let text = match skipped {
            0 => tr!(
                language,
                "Записан макрос {name}.",
                "Macro {name} was recorded."
            ),
            _ => tr!(
                language,
                "Записан макрос {name}. Не удалось записать действий: {skipped}, в коде они отмечены замечаниями.",
                "Macro {name} was recorded. Actions not recorded: {skipped}, they are marked with comments in the code."
            ),
        };
        self.say(ctx, text);
    }
}
