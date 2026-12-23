//! Проект LaTeX активной вкладки: файлы, структура, замечания и переходы.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use egui::Context;
use ro_documents::OpenDocument;
use ro_export::Papers as OpenPapers;
use ro_i18n::{Phrase, tr};
use ro_latex::Absent;
use ro_latex_files::{Desk, Tree, load, unsaved};
use ro_session::Revision;
use ro_shell::{Jump, TabId, jump};

use crate::app::App;
use crate::jobs::Report;

/// Сколько ждать паузы в наборе, прежде чем читать проект заново.
const PAUSE: f64 = 0.4;

/// Для чего прочитан проект: вкладка и состояние всех открытых файлов.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Key {
    pub tab: TabId,
    open: Vec<(Option<PathBuf>, Revision)>,
    /// Растёт, когда пользователь возвращается в окно: файлы могла изменить
    /// другая программа.
    visit: u64,
}

/// Прочитанный проект. `Err` — файла уже нет или он не читается.
pub type Read = Result<Arc<Tree>, Absent>;

#[derive(Default)]
pub(crate) struct Papers {
    known: Option<(Key, Read)>,
    /// Новое состояние и время, когда его заметили.
    changed: Option<(Key, f64)>,
    is_running: bool,
    is_away: bool,
    visit: u64,
    /// Место, с которого просили перейти, пока проект читается.
    wanted: Option<(TabId, usize)>,
}

impl Papers {
    /// Проект этой вкладки. После правки он ненадолго отстаёт от текста.
    pub fn tree(&self, tab: TabId) -> Option<&Arc<Tree>> {
        let (key, read) = self.known.as_ref()?;
        read.as_ref().ok().filter(|_| key.tab == tab)
    }
}

impl App {
    /// Читает проект активной вкладки, если что-то изменилось.
    pub(crate) fn watch_papers(&mut self, ctx: &Context) {
        let is_here = ctx.input(|input| input.viewport().focused.unwrap_or(true));
        if is_here && std::mem::take(&mut self.papers.is_away) {
            self.papers.visit += 1;
        }
        self.papers.is_away = !is_here;
        let Some(key) = self.papers_key() else {
            return;
        };
        let known = self.papers.known.as_ref().map(|(known, _)| known);
        if known == Some(&key) {
            self.papers.changed = None;
            if let Some((tab, at)) = self.papers.wanted.take()
                && tab == key.tab
            {
                self.follow_name(at);
            }
            return;
        }
        if self.papers.is_running {
            return;
        }
        let now = ctx.input(|input| input.time);
        if known.is_some_and(|known| known.tab == key.tab) && self.papers.wanted.is_none() {
            let changed = self.papers.changed.take();
            let since = changed.filter(|(old, _)| *old == key);
            let since = since.map_or(now, |(_, since)| since);
            if now - since < PAUSE {
                self.papers.changed = Some((key, since));
                ctx.request_repaint_after(Duration::from_secs_f64(PAUSE));
                return;
            }
        }
        self.read_papers(key);
    }

    /// Прочитан ли проект активной вкладки в том виде, в котором он открыт.
    pub(crate) fn settled_papers(&self) -> Option<Key> {
        let key = self.papers_key()?;
        let known = self.papers.known.as_ref();
        known.is_some_and(|(known, _)| *known == key).then_some(key)
    }

    /// Файлы проекта для сборки. Набранное, но не сохранённое в соседних
    /// вкладках важнее файлов.
    pub(crate) fn open_papers(&self) -> OpenPapers {
        let tabs = self.window.tabs().iter();
        let open = tabs.filter_map(|tab| match (&tab.document, &tab.source) {
            (OpenDocument::Latex(opened), Some(source)) => {
                let text = opened.session.model().text().to_owned();
                Some((source.path.clone(), text))
            }
            _ => None,
        });
        OpenPapers {
            open: open.collect(),
            allows: Some(Arc::new(|_: &Path| true)),
            offset_minutes: ro_host::utc_offset_minutes(),
        }
    }

    fn papers_key(&self) -> Option<Key> {
        let tab = self.window.active()?;
        if !matches!(tab.document, OpenDocument::Latex(_)) {
            return None;
        }
        let open = self.window.tabs().iter().filter_map(|tab| {
            let OpenDocument::Latex(opened) = &tab.document else {
                return None;
            };
            let place = tab.source.as_ref().map(|source| source.path.clone());
            Some((place, opened.session.revision()))
        });
        Some(Key {
            tab: tab.id(),
            open: open.collect(),
            visit: self.papers.visit,
        })
    }

    fn read_papers(&mut self, key: Key) {
        let Some(tab) = self.window.tab(key.tab) else {
            return;
        };
        let OpenDocument::Latex(own) = &tab.document else {
            return;
        };
        let open = self.open_papers().open;
        let place = tab.source.as_ref().map(|source| source.path.clone());
        let (name, text) = (tab.name.clone(), own.session.model().clone());
        self.papers.is_running = true;
        let title = Phrase::new("Проект LaTeX", "LaTeX project");
        self.jobs.start(title, None, move || {
            let desk = Desk {
                open: &open,
                allows: &|_: &Path| true,
            };
            let read = match &place {
                Some(place) => load(place, &desk),
                None => Ok(unsaved(&name, text.text())),
            };
            Report::Papers(Box::new((key, read.map(Arc::new))))
        });
    }

    pub(crate) fn papers_read(&mut self, key: Key, read: Read) {
        self.papers.is_running = false;
        self.papers.known = Some((key, read));
    }

    /// Переходит от имени у каретки к метке, источнику или файлу.
    pub(crate) fn follow_caret(&mut self) {
        if let Some(tab) = self.window.active()
            && let OpenDocument::Latex(opened) = &tab.document
        {
            self.follow_name(opened.session.selection().head);
        }
    }

    pub(crate) fn follow_name(&mut self, at: usize) {
        let Some(key) = self.papers_key() else {
            return;
        };
        let known = self.papers.known.as_ref();
        let Some((_, read)) = known.filter(|(known, _)| *known == key) else {
            // Места в старом разборе уже сдвинулись.
            self.papers.wanted = Some((key.tab, at));
            return;
        };
        let target = read.as_ref().ok().and_then(|tree| {
            let place = tree.project.target(tree.current, at)?;
            Some((place.file, place.range.start))
        });
        match target {
            Some((file, at)) => self.show_paper(file, at),
            None => self.complain(self.window.language.pick(
                "здесь нет имени метки, источника или файла, который есть в проекте",
                "there is no name of a label, source or file that the project has here",
            )),
        }
    }

    /// Показывает место в файле проекта.
    pub(crate) fn show_paper(&mut self, file: usize, at: usize) {
        let Some(id) = self.window.active_id() else {
            return;
        };
        let Some(tree) = self.papers.tree(id) else {
            return;
        };
        if file == tree.current {
            return self.show_offset(id, at);
        }
        if let Some(path) = tree.path(file) {
            self.show_file(path, at);
        }
    }

    /// Открывает файл проекта на этом месте.
    pub(crate) fn show_file(&mut self, path: PathBuf, at: usize) {
        self.landing = Some((path.clone(), at.to_string()));
        self.enqueue(vec![path]);
    }

    /// Показывает место в открытом файле LaTeX.
    pub(crate) fn show_offset(&mut self, id: TabId, at: usize) {
        let Some(tab) = self.window.tab_mut(id) else {
            return;
        };
        jump(&mut tab.document, Jump::Offset(at));
        self.wants_focus = true;
    }
}

/// Подпись файла проекта: замечаний в нём нет или их столько.
pub(crate) fn count_label(count: usize, language: ro_i18n::Language) -> String {
    tr!(language, "Замечаний: {count}", "Problems: {count}")
}
