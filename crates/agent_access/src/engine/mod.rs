//! Выполнение запросов.

mod batch;
mod capabilities;
mod change;
mod checks;
mod drafting;
mod export;
mod folder;
mod joining;
mod merge;
mod papers;
mod pictures;
mod portion;
mod reading;
mod recognition;
mod snapshot;
mod source;
mod spelling;
mod verify;

use std::path::{Path, PathBuf};

use ro_codecs::Limits;
use ro_documents::{OpenOptions, Password, spreadsheet_now};
use ro_i18n::Language;
use ro_tasks::Cancel;

use crate::contract::{ItemResult, Request, Response};
use crate::ledger::Ledger;
use crate::window::{OpenTab, tab_of};
use crate::{Access, Failure};
pub use drafting::{Draft, SlideReview, SlideReviews, proposal_mark};
use source::Cache;

/// Условия работы, заданные при запуске.
#[derive(Debug, Clone)]
pub struct Settings {
    pub access: Access,
    /// Папка журнала ключей. Без неё повтор распознаётся только по тому, что
    /// копия уже существует.
    pub state: Option<PathBuf>,
    /// Язык ответов, если запрос не указал свой.
    pub language: Language,
    pub limits: Limits,
    /// Пароли документов, которые назвал человек.
    pub passwords: Vec<Password>,
    /// Папка, где открытое окно оставляет запись для агентов. Без неё вкладки
    /// недоступны.
    pub window: Option<PathBuf>,
}

/// Ход выполнения.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Event<'a> {
    /// Начат шаг `done` из `total`.
    Step {
        done: usize,
        total: usize,
        name: &'a str,
    },
    /// Закончено задание пакета.
    Item(&'a ItemResult),
}

/// Один вызов: просьба об отмене и получатель сообщений о ходе.
pub struct Call<'a> {
    pub cancel: &'a Cancel,
    pub report: &'a dyn Fn(Event<'_>),
}

pub struct Engine {
    settings: Settings,
    ledger: Option<Ledger>,
    cache: Cache,
    /// Вкладка, если движок работает в окне.
    tab: Option<OpenTab>,
    /// Сервер отдельной вкладки привязан к запустившему его окну.
    /// При перезапуске номер вкладки может повториться.
    pub(crate) bound_window: Option<ro_channel::Record>,
}

/// Настройки одного запроса.
#[derive(Clone, Copy)]
pub(crate) struct Scope {
    pub language: Language,
}

impl Engine {
    pub fn new(settings: Settings) -> Result<Self, Failure> {
        let ledger = settings
            .state
            .as_deref()
            .map(|state| Ledger::open(&state.join("operations")));
        Ok(Self {
            ledger: ledger.transpose()?,
            cache: Cache::default(),
            settings,
            tab: None,
            bound_window: None,
        })
    }

    /// Движок для одной вкладки окна. Границы папок уже проверила программа,
    /// которая передала запрос; `folder` — её рабочая папка.
    pub fn for_tab(tab: OpenTab, folder: &Path, language: Language) -> Self {
        Self {
            settings: Settings {
                access: Access::unrestricted(folder),
                state: None,
                language,
                limits: Limits::default(),
                passwords: Vec::new(),
                window: None,
            },
            ledger: None,
            cache: Cache::default(),
            tab: Some(tab),
            bound_window: None,
        }
    }

    /// Вкладка этого движка, если путь указывает на неё, а не на файл.
    fn tab(&self, path: &str) -> Result<Option<&OpenTab>, Failure> {
        match (&self.tab, tab_of(path)) {
            (_, None) => Ok(None),
            (Some(tab), Some(_)) if tab.address == path => Ok(Some(tab)),
            _ => Err(crate::window::needs_file()),
        }
    }

    /// Не подключаться к следующему экземпляру приложения после его перезапуска.
    pub fn bind_window(&mut self) {
        self.bound_window = self
            .settings()
            .window
            .as_ref()
            .and_then(|folder| ro_channel::Record::read(&folder.join(crate::window::RECORD)));
        if self.bound_window.is_none() {
            self.settings.window = None;
        }
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// Выполняет запрос. Ответы и ошибки не зависят от того, кто вызвал.
    pub fn run(&self, request: &Request, call: &Call<'_>) -> Result<Response, Failure> {
        let scope = Scope {
            language: request.language().unwrap_or(self.settings.language),
        };
        call.cancel.check()?;
        if self.tab.is_none() && request.path().and_then(tab_of).is_some() {
            return self.forward(request, scope, call);
        }
        Ok(match request {
            Request::Capabilities(request) => {
                Response::Capabilities(Box::new(self.capabilities(request, scope)?))
            }
            Request::Inspect(request) => Response::Inspect(Box::new(self.inspect(request, scope)?)),
            Request::Read(request) => Response::Read(self.read(request, scope)?),
            Request::Search(request) => Response::Search(self.search(request, scope)?),
            Request::Spelling(request) => Response::Spelling(self.spelling(request, scope)?),
            Request::Preview(request) => Response::Preview(self.preview(request, scope, call)?),
            Request::Apply(request) => Response::Apply(self.apply(request, scope, call)?),
            Request::Batch(request) => Response::Batch(self.batch(request, scope, call)?),
            Request::Verify(request) => Response::Verify(self.verify(request, scope)?),
            Request::Export(request) => Response::Export(self.export(request, scope, call)?),
            Request::Snapshot(request) => {
                Response::Snapshot(Box::new(self.snapshot(request, scope, call)?))
            }
            Request::Folder(request) => Response::Folder(self.folder(request, scope, call)?),
            Request::Compare(request) => Response::Compare(self.compare(request, scope, call)?),
            Request::Merge(request) => Response::Merge(self.merge(request, scope, call)?),
            Request::Tabs(_) => Response::Tabs(self.tabs(scope)?),
            Request::Propose(_) => {
                return Err(Failure::invalid(
                    "propose относится к вкладке: path вида tab:7 выдаёт tabs. Файлы меняет apply",
                    "propose is about a tab: tabs gives a path such as tab:7. Use apply for files",
                ));
            }
        })
    }

    fn options(&self, scope: Scope) -> OpenOptions {
        let mut options = OpenOptions {
            limits: self.settings.limits,
            passwords: self.settings.passwords.clone(),
            ..OpenOptions::default()
        };
        options.environment.language = scope.language;
        options.environment.now = spreadsheet_now(ro_host::utc_offset_minutes());
        options.environment.seed = options.environment.now.to_bits();
        options
    }
}
