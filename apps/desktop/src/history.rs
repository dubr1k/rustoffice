//! Окно версий: что сохранялось раньше, чем оно отличается и как его вернуть.

mod dialog;
mod journal;
mod panel;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

// Поздний результат не должен попасть в другую вкладку или заново открытую панель.
fn next_request() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

use egui::Context;
use rfd::AsyncFileDialog;
use ro_commands::Difference;
use ro_documents::{DocumentKind, OpenDocument, local_seconds};
use ro_i18n::Phrase;
use ro_session::{Event, Lane};
use ro_shell::versions::{differences, keep, open_other, open_version};
use ro_shell::{TabId, Target};
use ro_storage::{Version, Versions};

use crate::app::App;
use crate::jobs::{Report, wait};

const READ: Phrase = Phrase::new("История версий", "Version history");
const COMPARE: Phrase = Phrase::new("Сравнение", "Comparison");

/// С чем сравнивается документ.
#[derive(Debug, Clone, PartialEq)]
enum Choice {
    /// Журнал правок с открытия документа.
    Journal,
    Version(Version),
    File(PathBuf),
}

/// Открытое окно версий.
pub struct History {
    session: u64,
    expanded: bool,
    naming: bool,
    named_only: bool,
    pending: Option<Wish>,
    tab: TabId,
    kind: DocumentKind,
    title: String,
    /// Файл документа. Без него сохранённых версий нет.
    path: Option<PathBuf>,
    is_read_only: bool,
    /// Новые первыми. `None` — список ещё читается.
    versions: Option<Vec<Version>>,
    /// Файлы, выбранные для сравнения.
    files: Vec<PathBuf>,
    chosen: Option<Choice>,
    /// Правки с открытия, новые первыми.
    events: Vec<Event>,
    /// Имена участников совместной работы.
    names: BTreeMap<Lane, String>,
    /// Сравнивать с предыдущей версией, а не с открытым документом.
    is_step: bool,
    /// Номер последнего сравнения: итог прежнего не показывается.
    number: u64,
    found: Option<Result<Vec<Difference>, String>>,
    /// Название новой версии.
    name: String,
    confirm: Option<Confirmation>,
    /// Содержимое открытого документа совпадает с этой записью на диске.
    saved: Option<String>,
}

#[derive(Clone, Copy)]
enum Confirmation {
    Restore,
    Remove,
    Forget,
    ForgetAll,
}

/// Итог фоновой работы окна.
pub enum Outcome {
    Listed(u64, Vec<Version>),
    /// Версия сохранена или удалена, список изменился.
    Changed(u64, Result<Vec<Version>, String>),
    Picked(u64, Option<PathBuf>),
    Compared(u64, Result<Vec<Difference>, String>),
    /// Документ из версии, который встаёт на место открытого.
    Returned(Target, Result<Box<OpenDocument>, String>),
}

/// Чего хочет пользователь.
enum Wish {
    Expand,
    Name,
    Restore,
    Compare,
    PickFile,
    OpenCopy,
    Return,
    Keep,
    Remove,
    Forget,
    /// Удалить историю всех документов.
    ForgetAll,
    /// Хранить ли версии при сохранении.
    Record(bool),
    Close,
}

/// Название копии: имя файла и время версии.
fn copy_name(title: &str, version: &Version) -> String {
    let path = Path::new(title);
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let time = time(version).replace(':', "-");
    match path.extension() {
        Some(extension) => format!("{stem} ({time}).{}", extension.to_string_lossy()),
        None => format!("{stem} ({time})"),
    }
}

fn time(version: &Version) -> String {
    local_seconds(version.saved_at, ro_host::utc_offset_minutes())
}

impl App {
    /// История версий, если её ведут.
    pub(crate) fn recorded(&self) -> Option<Versions> {
        let is_on = self.shared.settings.keeps_versions;
        self.versions.clone().filter(|_| is_on)
    }

    pub(crate) fn show_history(&mut self) {
        let panels = &mut self.window.panels;
        panels.discussion = false;
        panels.versions = !panels.versions || panels.focus;
        panels.focus = false;
        self.wants_focus = true;
        self.sync_history();
    }

    pub(crate) fn show_journal(&mut self) {
        if !self.window.panels.versions || self.window.panels.focus {
            self.show_history();
        }
        if let Some(history) = &mut self.history {
            history.chosen = Some(Choice::Journal);
            history.pending = Some(Wish::Expand);
        }
    }

    pub(crate) fn sync_history(&mut self) {
        if !self.window.panels.versions {
            self.history = None;
            return;
        }
        let Some(tab) = self.window.active() else {
            self.history = None;
            return;
        };
        let id = tab.id();
        let path = tab.source.as_ref().map(|source| &source.path);
        if let Some(history) = &mut self.history
            && history.tab == id
            && history.path.as_ref() == path
        {
            history.is_read_only = tab.document.read_only().is_some();
            if tab.document.is_dirty() {
                history.saved = None;
            } else if history.saved.is_none() {
                history.saved = tab.source.as_ref().map(|s| s.revision.to_string());
            }
            return;
        }
        let session = next_request();
        let path = path.cloned();
        self.history = Some(History {
            session,
            expanded: false,
            naming: false,
            named_only: false,
            pending: None,
            tab: id,
            kind: tab.document.kind(),
            title: tab.name.clone(),
            is_read_only: tab.document.read_only().is_some(),
            versions: path.is_none().then(Vec::new),
            path: path.clone(),
            files: Vec::new(),
            chosen: path.is_none().then_some(Choice::Journal),
            events: Vec::new(),
            names: BTreeMap::new(),
            is_step: false,
            number: 0,
            found: None,
            name: String::new(),
            confirm: None,
            saved: tab
                .source
                .as_ref()
                .filter(|_| !tab.document.is_dirty())
                .map(|s| s.revision.to_string()),
        });
        match (path, self.versions.clone()) {
            (Some(path), Some(versions)) => self.jobs.start(READ, None, move || {
                Report::History(Outcome::Listed(session, versions.list(&path)))
            }),
            _ => {
                if let Some(history) = &mut self.history {
                    history.versions = Some(Vec::new());
                }
            }
        }
    }

    pub(crate) fn history_report(&mut self, ctx: &Context, outcome: Outcome) {
        let history = self.history.as_mut();
        match outcome {
            Outcome::Listed(session, versions) => {
                if let Some(history) = history.filter(|history| history.session == session) {
                    // Сравниваем с ближайшим отличным снимком. При несохранённых
                    // правках начинаем с последней записи, даже если она одна.
                    let first = versions
                        .iter()
                        .find(|v| Some(&v.revision) != history.saved.as_ref())
                        .or(versions.first())
                        .cloned();
                    history.versions = Some(versions);
                    history.chosen = Some(first.map_or(Choice::Journal, Choice::Version));
                    self.compare_versions();
                }
            }
            Outcome::Changed(session, result) => match result {
                Ok(versions) => {
                    let Some(history) = history.filter(|history| history.session == session) else {
                        return;
                    };
                    if !history.expanded {
                        history.chosen = versions.first().cloned().map(Choice::Version);
                    } else if let Some(Choice::Version(chosen)) = &history.chosen
                        && !versions.contains(chosen)
                    {
                        history.chosen = Some(
                            versions
                                .first()
                                .cloned()
                                .map_or(Choice::Journal, Choice::Version),
                        );
                    }
                    history.versions = Some(versions);
                    history.confirm = None;
                    self.compare_versions();
                }
                Err(reason) => self.complain(&reason),
            },
            Outcome::Picked(session, Some(path)) => {
                if let Some(history) = history.filter(|history| history.session == session) {
                    if !history.files.contains(&path) {
                        history.files.push(path.clone());
                    }
                    history.chosen = Some(Choice::File(path));
                    if let Some(tab) = self.window.tab_mut(history.tab) {
                        history.events = tab.document.events();
                        history.names = self.coediting.names(history.tab);
                    }
                    history.expanded = true;
                    self.compare_versions();
                }
            }
            Outcome::Picked(_, None) => {}
            Outcome::Compared(number, result) => {
                if let Some(history) = history.filter(|history| history.number == number) {
                    history.found = Some(result);
                }
            }
            Outcome::Returned(target, result) => self.returned(ctx, target, result),
        }
    }

    /// Ставит версию на место документа, если его с тех пор не меняли.
    fn returned(
        &mut self,
        ctx: &Context,
        target: Target,
        result: Result<Box<OpenDocument>, String>,
    ) {
        let language = self.window.language;
        let document = match result {
            Ok(document) => document,
            Err(reason) => return self.complain(&reason),
        };
        let tab = self.window.tab_mut(target.tab);
        let Some(tab) = tab.filter(|tab| tab.target() == target) else {
            return self.complain(language.pick(
                "документ изменился, версия не возвращена",
                "the document has changed, the version was not restored",
            ));
        };
        let old = tab.document.id();
        tab.replace(*document);
        self.history = None;
        self.inspector.forget(old);
        // Прокрутка и вёрстка прежнего документа к новому не подходят.
        self.views.remove(&target.tab);
        self.assistant.forget(target.tab);
        self.recognized
            .retain(|(other, ..)| other.tab != target.tab);
        self.wants_focus = true;
        let text = language.pick(
            "Версия возвращена. Файл изменится после сохранения, прежнее состояние осталось в истории.",
            "The version is restored. The file changes when you save it, the previous state is kept in the history.",
        );
        self.say(ctx, text.to_owned());
    }

    /// Сравнивает выбранное в фоне.
    fn compare_versions(&mut self) {
        let options = self.options();
        let language = self.window.language;
        let versions = self.versions.clone();
        let Some(history) = &mut self.history else {
            return;
        };
        if let Some(Choice::Version(version)) = &history.chosen
            && history.versions.as_ref().and_then(|v| v.last()) == Some(version)
        {
            history.is_step = false;
        }
        if !history.expanded {
            return;
        }
        history.found = None;
        history.number = next_request();
        let number = history.number;
        let (Some(chosen), Some(tab)) = (history.chosen.clone(), self.window.tab(history.tab))
        else {
            return;
        };
        if chosen == Choice::Journal {
            return;
        }
        let current = tab.document.clone();
        let path = history.path.clone();
        let previous = match &chosen {
            Choice::Version(version) if history.is_step => {
                let all = history.versions.iter().flatten();
                let mut older = all.skip_while(|other| *other != version).skip(1);
                Some(older.next().cloned())
            }
            _ => None,
        };
        self.jobs.start(COMPARE, None, move || {
            let open = |version: &Version| match (&versions, &path) {
                (Some(versions), Some(path)) => open_version(versions, path, version, &options),
                _ => Err(String::new()),
            };
            let found = match &chosen {
                Choice::Journal => Ok(Vec::new()),
                Choice::File(path) => open_other(path, &options)
                    .and_then(|other| differences(&other, &current, language)),
                Choice::Version(version) => {
                    open(version).and_then(|document| match previous {
                        // Первую версию сравнивать не с чем.
                        Some(None) => Ok(Vec::new()),
                        Some(Some(older)) => {
                            open(&older).and_then(|older| differences(&older, &document, language))
                        }
                        None => differences(&document, &current, language),
                    })
                }
            };
            Report::History(Outcome::Compared(number, found))
        });
    }

    /// Показывает окно и выполняет выбранное.
    pub(crate) fn show_versions(&mut self, ctx: &Context) {
        let is_recording = self.shared.settings.keeps_versions;
        let Some(history) = &mut self.history else {
            return;
        };
        let wish = if history.is_modal() {
            history.show(ctx, &self.shared.kit, is_recording)
        } else {
            history.pending.take()
        };
        let Some(wish) = wish else {
            return;
        };
        match wish {
            Wish::Expand | Wish::Name | Wish::Restore => {
                let id = history.tab;
                if !self.settle(id) {
                    return;
                }
                let (Some(history), Some(tab)) = (self.history.as_mut(), self.window.tab_mut(id))
                else {
                    return;
                };
                match wish {
                    Wish::Name => history.naming = true,
                    Wish::Restore => history.confirm = Some(Confirmation::Restore),
                    _ => {
                        history.expanded = true;
                        history.events = tab.document.events();
                        history.names = self.coediting.names(id);
                        history.is_step = false;
                        self.compare_versions();
                    }
                }
                ctx.request_repaint();
            }
            Wish::Compare => self.compare_versions(),
            Wish::PickFile => {
                let id = history.tab;
                if self.settle(id) {
                    self.pick_other();
                }
            }
            Wish::OpenCopy => {
                let id = history.tab;
                if self.settle(id) {
                    self.open_copy();
                }
            }
            Wish::Return => self.return_version(),
            Wish::Keep => self.keep_version(),
            Wish::Remove => {
                if let Some(Choice::Version(version)) = history.chosen.clone() {
                    self.change_history(move |versions, path| versions.remove(path, &version));
                }
            }
            Wish::Forget => {
                self.change_history(Versions::forget);
            }
            Wish::ForgetAll => {
                self.change_history(|versions, _| versions.forget_all());
            }
            Wish::Record(is_on) => self.shared.settings.keeps_versions = is_on,
            Wish::Close => {
                history.expanded = false;
                history.found = None;
                history.events.clear();
                history.name.clear();
                self.wants_focus = true;
            }
        }
    }

    fn pick_other(&mut self) {
        let language = self.window.language;
        let Some(history) = &self.history else {
            return;
        };
        let (session, kind) = (history.session, history.kind);
        let mut dialog = AsyncFileDialog::new()
            .set_title(language.pick("Сравнить с файлом", "Compare with a file"))
            .add_filter(kind.name().get(language), kind.extensions());
        if let Some(folder) = history.path.as_ref().and_then(|path| path.parent()) {
            dialog = dialog.set_directory(folder);
        }
        let picked = dialog.pick_file();
        let title = Phrase::new("Выбор файла", "Choosing a file");
        self.jobs.start(title, None, move || {
            let path = wait(picked).map(|file| file.path().to_owned());
            Report::History(Outcome::Picked(session, path))
        });
    }

    /// Открывает версию новым документом рядом.
    fn open_copy(&mut self) {
        let options = self.options();
        let Some(history) = self.history.take() else {
            return;
        };
        let (Some(Choice::Version(version)), Some(path), Some(versions)) =
            (history.chosen, history.path, self.versions.clone())
        else {
            return;
        };
        let name = copy_name(&history.title, &version);
        self.jobs.start(READ, None, move || {
            let document = open_version(&versions, &path, &version, &options);
            Report::Template(document.map(|document| Box::new((name, document))), None)
        });
    }

    fn return_version(&mut self) {
        let options = self.options();
        let language = self.window.language;
        let Some(history) = self.history.take() else {
            return;
        };
        let (Some(Choice::Version(version)), Some(path), Some(versions), Some(tab)) = (
            history.chosen,
            history.path,
            self.versions.clone(),
            self.window.tab(history.tab),
        ) else {
            return;
        };
        let (target, current) = (tab.target(), tab.document.clone());
        self.jobs.start(READ, None, move || {
            // Читаем выбранную версию до пополнения истории: при достижении
            // лимита новая запись может вытеснить самую старую.
            let document =
                open_version(&versions, &path, &version, &options).and_then(|document| {
                    keep(&versions, &path, &current, None, language)?;
                    Ok(document)
                });
            Report::History(Outcome::Returned(target, document.map(Box::new)))
        });
    }

    fn keep_version(&mut self) {
        let language = self.window.language;
        let (Some(history), Some(versions)) = (&mut self.history, self.versions.clone()) else {
            return;
        };
        let (Some(path), Some(tab)) = (history.path.clone(), self.window.tab(history.tab)) else {
            return;
        };
        history.naming = false;
        let name = std::mem::take(&mut history.name).trim().to_owned();
        let (id, document) = (history.session, tab.document.clone());
        self.jobs.start(READ, None, move || {
            let kept = keep(&versions, &path, &document, Some(&name), language);
            let list = kept.map(|()| versions.list(&path));
            Report::History(Outcome::Changed(id, list))
        });
    }

    fn change_history(
        &mut self,
        change: impl FnOnce(&Versions, &Path) -> Result<(), ro_storage::StorageError> + Send + 'static,
    ) {
        use ro_i18n::Localize;
        let language = self.window.language;
        let (Some(history), Some(versions)) = (&self.history, self.versions.clone()) else {
            return;
        };
        // У нового документа файла нет, но историю остальных удалить можно.
        let (path, id) = (history.path.clone().unwrap_or_default(), history.session);
        self.jobs.start(READ, None, move || {
            let done = change(&versions, &path).map_err(|error| error.localize(language));
            let list = done.map(|()| versions.list(&path));
            Report::History(Outcome::Changed(id, list))
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_is_named_after_the_version() {
        let version = Version {
            revision: String::new(),
            saved_at: 0,
            size: 0,
            name: None,
        };
        let name = copy_name("Отчёт.docx", &version);
        assert!(name.starts_with("Отчёт (1970") || name.starts_with("Отчёт (1969"));
        assert!(name.ends_with(").docx") && !name.contains(':'));
    }
}
