//! Запуск макроса на черновике документа.

use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use ro_basic::value::Value;
use ro_basic::{Event, Failure, Limits, Locale, Machine, Program, Source, SourceKind, isolated};
use ro_commands::{AnyDraft, CommandError, ErrorCode, Plan, draft};
use ro_documents::OpenDocument;
use ro_i18n::{Language, Localize, Phrase, localized_error, tr};
use ro_macros::{ModuleKind, Project};

use crate::desk::Desk;
use crate::excel::Excel;
use crate::form::Forms;
use crate::occasion::{Handlers, Occasion};
use crate::power_point::PowerPoint;
use crate::stage::Stage;
use crate::suite::Suite;
use crate::word::Word;

const LABEL: Phrase = Phrase::new("Макрос", "Macro");

/// Макрос, готовый к запуску. Документ он держит копией, поэтому работать
/// может в другом потоке.
pub struct Errand {
    draft: AnyDraft,
    project: Arc<Project>,
    /// Имя файла, которое увидит код.
    name: String,
    work: Work,
    language: Language,
}

/// С чего код начинает.
enum Work {
    /// Модуль и процедура без аргументов.
    Procedure(String, String),
    /// События по порядку.
    Occasions(Vec<Occasion>),
}

/// Часть работы, уже привязанная к объектам документа.
enum Step {
    Call(String, String),
    /// События об одном и том же и есть ли у них `Cancel`.
    Fire(Vec<Event>, bool),
}

/// Чем закончилась работа.
#[derive(Default)]
pub struct Outcome {
    /// Правка одним шагом отмены. `None` — документ не изменился.
    pub plan: Option<Plan>,
    /// Обработчик отказался от действия через `Cancel`.
    pub is_refused: bool,
}

/// Почему макрос не закончил работу. Документ при этом не изменился.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stopped {
    /// Код модуля не разобрать.
    Mistake {
        module: String,
        line: usize,
        text: String,
    },
    Failure(Box<Failure>),
    /// Для работы не хватило ресурсов компьютера.
    Broken,
}

impl Localize for Stopped {
    fn localize(&self, language: Language) -> String {
        match self {
            Self::Mistake { module, line, text } => tr!(
                language,
                "{module}, строка {line}: {text}",
                "{module}, line {line}: {text}"
            ),
            Self::Failure(own) => own.localize(language),
            Self::Broken => language
                .pick(
                    "программа не смогла выполнить макрос",
                    "the program could not run the macro",
                )
                .to_owned(),
        }
    }
}

localized_error!(Stopped);

impl Errand {
    /// Готовит запуск процедуры без аргументов. Сам ничего не выполняет.
    pub fn new(
        document: &OpenDocument,
        name: String,
        (module, procedure): (&str, &str),
        language: Language,
    ) -> Result<Self, CommandError> {
        let work = Work::Procedure(module.to_owned(), procedure.to_owned());
        Self::ready(document, name, work, language)
    }

    /// Готовит ответ кода на события документа. Их сообщает только окно, и
    /// только коду, которому человек разрешил работать.
    pub fn respond(
        document: &OpenDocument,
        name: String,
        occasions: Vec<Occasion>,
        language: Language,
    ) -> Result<Self, CommandError> {
        Self::ready(document, name, Work::Occasions(occasions), language)
    }

    fn ready(
        document: &OpenDocument,
        name: String,
        work: Work,
        language: Language,
    ) -> Result<Self, CommandError> {
        let project = document.macros().ok_or_else(|| {
            let text = Phrase::new("в документе нет макросов", "the document has no macros");
            CommandError::new(ErrorCode::NotFound, &text)
        })?;
        let damaged = project.modules.iter().find(|own| own.is_damaged);
        if project.is_damaged || damaged.is_some() {
            return Err(CommandError::new(
                ErrorCode::Unreadable,
                &Phrase::new(
                    "проект VBA повреждён, запускать его часть нельзя",
                    "the VBA project is damaged and cannot be run in part",
                ),
            ));
        }
        Ok(Self {
            draft: draft(document, language)?,
            project: Arc::clone(project),
            name,
            work,
            language,
        })
    }

    /// Выполняет макрос. При ошибке правки пропадают вместе с черновиком.
    pub fn run(
        self,
        desk: &mut (dyn Desk + Send),
        stop: Arc<AtomicBool>,
    ) -> Result<Outcome, Stopped> {
        // Значения языка живут в одном потоке, поэтому всё создаётся внутри.
        let done = isolated(move || self.perform(desk, stop));
        done.ok().flatten().unwrap_or(Err(Stopped::Broken))
    }

    fn perform(self, desk: &mut dyn Desk, stop: Arc<AtomicBool>) -> Result<Outcome, Stopped> {
        let sources: Vec<Source> = self.project.modules.iter().map(source).collect();
        let program = Program::new(&sources, &self.project.constants);
        let program = program.map_err(|own| Stopped::Mistake {
            line: own.problem.line,
            text: own.problem.localize(self.language),
            module: own.module,
        })?;
        let now = desk.now();
        let (name, language) = (self.name, self.language);
        let kind = match &self.draft {
            AnyDraft::Sheets(_) => ro_macros::Program::Excel,
            AnyDraft::Writer(_) => ro_macros::Program::Word,
            AnyDraft::Slides(_) => ro_macros::Program::PowerPoint,
        };
        let mut suite: Box<dyn Suite> = match self.draft {
            AnyDraft::Sheets(own) => Box::new(Excel::new(*own, &self.project, name, language, now)),
            AnyDraft::Writer(own) => Box::new(Word::new(*own, name, language)),
            AnyDraft::Slides(own) => Box::new(PowerPoint::new(*own, name, language)),
        };
        let steps = match self.work {
            Work::Procedure(module, procedure) => vec![Step::Call(module, procedure)],
            Work::Occasions(all) => {
                let handlers = Handlers::new(Arc::clone(&self.project), kind);
                let own = all.iter();
                own.flat_map(|own| {
                    let events = Step::Fire(suite.occasion(own), own.has_cancel());
                    let autos = handlers.autos(own.names(kind).auto).into_iter();
                    let autos = autos.map(|(module, name)| Step::Call(module, name));
                    std::iter::once(events).chain(autos).collect::<Vec<_>>()
                })
                .collect()
            }
        };
        let locale = Locale { language };
        let mut stage = Stage {
            suite,
            forms: Forms::new(Arc::clone(&self.project), locale),
            desk,
            locale,
            waited: Duration::ZERO,
        };
        let machine = Machine::new(Rc::new(program), &mut stage, Limits::default(), stop);
        let done = machine.and_then(|mut machine| perform(&mut machine, steps, locale));
        let is_refused = done.map_err(Stopped::Failure)?;
        Ok(Outcome {
            plan: stage.suite.finish(LABEL),
            is_refused,
        })
    }
}

/// Выполняет части по порядку. `true` — код отказался от действия, и остальное
/// уже не нужно.
fn perform(
    machine: &mut Machine<'_>,
    steps: Vec<Step>,
    locale: Locale,
) -> Result<bool, Box<Failure>> {
    for step in steps {
        match step {
            Step::Call(module, procedure) => {
                machine.call(&module, &procedure, Vec::new())?;
            }
            Step::Fire(events, has_cancel) => {
                // Ответ одного обработчика видит следующий.
                let mut cancel = Value::Boolean(false);
                for mut event in events {
                    match event.given.last_mut().filter(|_| has_cancel) {
                        Some(last) => *last = std::mem::take(&mut cancel),
                        None => {
                            machine.fire(&event)?;
                            continue;
                        }
                    }
                    let after = machine.fire(&event)?;
                    cancel = after
                        .into_iter()
                        .next_back()
                        .unwrap_or(Value::Boolean(false));
                }
                if cancel.truth(locale).unwrap_or(false) {
                    return Ok(true);
                }
            }
        }
    }
    Ok(false)
}

fn source(module: &ro_macros::Module) -> Source {
    Source {
        name: module.name.clone(),
        kind: match module.kind {
            ModuleKind::Procedural => SourceKind::Standard,
            ModuleKind::Class => SourceKind::Class,
            ModuleKind::Document => SourceKind::Object,
            // Без описания окна от формы остаётся только код.
            ModuleKind::Form => SourceKind::Form,
        },
        text: module.code.clone(),
    }
}
