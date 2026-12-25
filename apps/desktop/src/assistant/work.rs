//! Запросы помощника и применение его предложений.

use std::sync::Arc;

use egui::Context;
use ro_ai_context::Pages;
use ro_ai_local::{Found, discover};
use ro_ai_proposals::{Proposal, prompt, repair};
use ro_i18n::{Language, Localize, Phrase, tr};
use ro_session::Author;
use ro_shell::TabId;
use ro_tasks::Cancel;

use super::{Assistant, Stage, Step, Talk};
use crate::app::App;
use crate::dialogs::sentence;
use crate::jobs::Report;

impl Assistant {
    pub(crate) fn services(&mut self, found: Vec<Found>) {
        self.form.receive(found);
    }

    pub(crate) fn indexed(&mut self, pages: Option<Box<Pages>>) {
        self.is_indexing = false;
        self.index = pages.map(|known| Arc::new(*known));
    }

    /// Фоновая работа упала. Если это был запрос, ответа он уже не даст.
    pub(crate) fn recover(&mut self, language: Language) {
        self.form.stop_search();
        self.is_indexing = false;
        for talk in self.talks.values_mut() {
            if matches!(talk.stage, Stage::Waiting { .. }) {
                talk.stop();
                let text = language.pick("Запрос не выполнен.", "The request was not completed.");
                talk.stage = Stage::Failed(text.to_owned());
            }
        }
    }
}

impl Talk {
    fn proposal(&mut self) -> Option<&mut Proposal> {
        match &mut self.stage {
            Stage::Ready(proposal) => Some(proposal),
            _ => None,
        }
    }

    fn fail(&mut self, reason: &str) {
        self.stage = Stage::Failed(sentence(reason));
    }
}

impl App {
    pub(crate) fn assist(&mut self, ctx: &Context, step: Step) {
        match step {
            Step::Connect(connection) => {
                // Прежняя служба больше не выбрана, её ответы не нужны.
                for talk in self.assistant.talks.values_mut() {
                    talk.stop();
                    if matches!(talk.stage, Stage::Waiting { .. }) {
                        talk.stage = Stage::Compose;
                    }
                }
                self.shared.settings.assistant = connection;
                self.assistant.form.close();
            }
            Step::Discover => self.discover(),
            Step::Ask => self.ask_model(ctx, false),
            Step::Repair => self.ask_model(ctx, true),
            Step::Index => self.index_pages(),
            Step::Show(at) => {
                let language = self.window.language;
                if let Some(tab) = self.window.active_mut()
                    && !ro_commands::go_to(&mut tab.document, &at)
                {
                    let text = language.pick(
                        "этого места в документе уже нет",
                        "this place is no longer in the document",
                    );
                    self.complain(text);
                }
            }
            Step::Stop | Step::Refuse => {
                if let Some(talk) = self.talk() {
                    talk.stop();
                    talk.stage = Stage::Compose;
                    talk.reading.close();
                }
                self.wants_focus = true;
            }
            Step::Check => self.check(),
            Step::ConfirmWord(target, place, text) => {
                let language = self.window.language;
                let Some(tab) = self
                    .window
                    .active_mut()
                    .filter(|tab| tab.target() == target && tab.document.read_only().is_none())
                else {
                    self.complain(language.pick(
                        "PDF изменился. Проверьте слово ещё раз.",
                        "PDF changed. Review the word again.",
                    ));
                    return;
                };
                let result = tab.document.act_as(Author::Assistant, |doc| {
                    ro_shell::actions::run_grouped(
                        doc,
                        &ro_shell::Action::OcrWord(place, text),
                        language,
                        None,
                    )
                });
                self.answer_edit(result);
            }
            Step::Accept => self.accept(ctx),
        }
    }

    fn talk(&mut self) -> Option<&mut Talk> {
        let id = self.window.active_id()?;
        Some(self.assistant.talks.entry(id).or_default())
    }

    fn discover(&mut self) {
        self.assistant.form.start_search();
        let title = Phrase::new("Поиск моделей", "Looking for models");
        let cancel = Cancel::new();
        self.jobs.start(title, Some(cancel.clone()), move || {
            Report::Services(discover(&cancel))
        });
    }

    fn index_pages(&mut self) {
        let Some(tab) = self.window.active() else {
            return;
        };
        let document = tab.document.clone();
        self.assistant.is_indexing = true;
        let title = Phrase::new(
            "Чтение страниц для помощника",
            "Reading pages for the assistant",
        );
        self.jobs.start(title, None, move || {
            Report::Indexed(Pages::of(&document).map(Box::new))
        });
    }

    /// Спрашивает модель. `is_repair` — просит исправить прежнее предложение.
    fn ask_model(&mut self, ctx: &Context, is_repair: bool) {
        let language = self.window.language;
        let Some(tab) = self.window.active() else {
            return;
        };
        let (id, document) = (tab.id(), tab.document.clone());
        // Уходит ровно тот фрагмент, который показан в панели.
        let context = self.assistant.preview.as_ref();
        let context = context
            .filter(|known| known.key.0 == document.id() && known.key.1 == document.revision());
        let context = context.map(|known| known.context.clone());
        let ready = self.assistant.talks.get(&id).map(|talk| &talk.stage);
        let ready = match ready {
            Some(Stage::Ready(proposal)) if is_repair => Some(proposal),
            _ => None,
        };
        // Исправление относится к тому же фрагменту, что и сам ответ.
        let context = match ready {
            Some(proposal) => Some(Ok(Arc::new(proposal.context.clone()))),
            None if is_repair => None,
            None => context,
        };
        let Some(Ok(mut context)) = context else {
            return;
        };
        let Some(talk) = self.assistant.talks.get(&id) else {
            return;
        };
        let prompt = match ready {
            Some(known) => repair(&context, &talk.instruction, &known.suggestions, language),
            None if talk.reading.active() => {
                let Some(request) = talk.reading.request(&mut context, language) else {
                    return;
                };
                request
            }
            None => prompt(&context, &talk.instruction, language),
        };
        let Some(connection) = &self.shared.settings.assistant else {
            return;
        };
        let provider = connection.provider(&self.assistant.form.key);
        self.assistant.next += 1;
        let number = self.assistant.next;
        let talk = self.assistant.talks.entry(id).or_default();
        let provider = match provider {
            Ok(provider) => provider,
            Err(error) => return talk.fail(&error.localize(language)),
        };
        let cancel = Cancel::new();
        talk.stop();
        talk.is_updated = false;
        talk.stage = Stage::Waiting {
            number,
            cancel: cancel.clone(),
            started: ctx.input(|input| input.time),
        };
        let title = Phrase::new("Запрос к модели", "Asking the model");
        self.jobs.start(title, Some(cancel.clone()), move || {
            let reply = provider.ask(&prompt, &cancel);
            let result = reply
                .map_err(|error| error.localize(language))
                .and_then(|reply| {
                    let proposal = Proposal::read(&document, &context, &reply, language);
                    proposal.map_err(|error| error.localize(language))
                });
            Report::Answered(id, number, result.map(Box::new))
        });
    }

    /// Ответ нужен, только если его ещё ждут в той же вкладке.
    pub(crate) fn answered(
        &mut self,
        ctx: &Context,
        id: TabId,
        number: u64,
        result: Result<Box<Proposal>, String>,
    ) {
        let Some(talk) = self.assistant.talks.get_mut(&id) else {
            return;
        };
        let is_expected = |known: &Stage| match known {
            Stage::Waiting {
                number: known,
                cancel,
                ..
            } => (*known == number).then(|| cancel.is_cancelled()),
            _ => None,
        };
        match (is_expected(&talk.stage), result) {
            (None, _) => return,
            // Запрос остановили кнопкой в строке состояния.
            (Some(true), _) => talk.stage = Stage::Compose,
            (Some(false), Ok(proposal)) => talk.stage = Stage::Ready(proposal),
            (Some(false), Err(reason)) => talk.fail(&reason),
        }
        if self.window.active_id() != Some(id)
            && let Some(tab) = self.window.tab(id)
        {
            let name = &tab.name;
            let text = tr!(
                self.window.language,
                "Помощник ответил в «{name}».",
                "The assistant has answered in “{name}”."
            );
            self.say(ctx, text);
        }
    }

    /// Сверяет предложение с нынешним документом и пересчитывает последствия.
    fn check(&mut self) {
        let language = self.window.language;
        let Some(tab) = self.window.active() else {
            return;
        };
        let Some(talk) = self.assistant.talks.get_mut(&tab.id()) else {
            return;
        };
        let Some(proposal) = talk.proposal() else {
            return;
        };
        let was_current = proposal.context.is_current(&tab.document);
        match proposal.refresh(&tab.document, language) {
            // Выбор правок тоже меняет последствия, но документ тот же.
            Ok(is_same) => talk.is_updated = !is_same && !was_current,
            Err(error) => talk.fail(&error.localize(language)),
        }
    }

    fn accept(&mut self, ctx: &Context) {
        let language = self.window.language;
        let Some(tab) = self.window.active_mut() else {
            return;
        };
        let Some(talk) = self.assistant.talks.get_mut(&tab.id()) else {
            return;
        };
        let Some(proposal) = talk.proposal() else {
            return;
        };
        let done = tab.document.act_as(Author::Assistant, |document| {
            proposal.apply(document, language)
        });
        match done {
            Ok(count) => {
                self.macros.overlook(tab.id());
                *talk = Talk {
                    wants_all: talk.wants_all,
                    ..Talk::default()
                };
                let text = tr!(
                    language,
                    "Применено правок: {count}. Их можно отменить одним шагом.",
                    "Changes applied: {count}. They can be undone in one step."
                );
                self.say(ctx, text);
                self.wants_focus = true;
            }
            Err(error) => talk.fail(&error.localize(language)),
        }
    }
}
