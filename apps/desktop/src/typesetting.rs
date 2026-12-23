//! Страницы LaTeX рядом с исходником: сборка идёт в стороне от окна.

use std::path::PathBuf;

use ro_export::{Remark, Typeset};
use ro_i18n::{Localize, Phrase};
use ro_latex_view::{Mode, PageMap, PagePlace};
use ro_shell::TabId;

use crate::app::App;
use crate::jobs::Report;
use crate::papers::Key;
use crate::views::View;

pub(crate) const WAITING: Phrase = Phrase::new("Страницы собираются…", "Typesetting the pages…");
const TITLE: Phrase = Phrase::new("Сборка LaTeX", "Typesetting LaTeX");

/// Итог сборки. `Err` — почему страниц нет.
pub type Built = Result<Box<Typeset>, String>;

/// Что известно о последней сборке.
pub(crate) struct Known {
    tab: TabId,
    pub files: Vec<PathBuf>,
    pub remarks: Vec<Remark>,
    pub error: Option<String>,
}

#[derive(Default)]
pub(crate) struct Typesetting {
    /// Состояние файлов, для которого сборка уже начата.
    asked: Option<Key>,
    is_running: bool,
    known: Option<Known>,
}

impl Typesetting {
    /// Замечания последней сборки этой вкладки.
    pub fn known(&self, tab: TabId) -> Option<&Known> {
        self.known.as_ref().filter(|known| known.tab == tab)
    }
}

impl App {
    /// Собирает страницы активной вкладки, если их видно и они устарели.
    pub(crate) fn typeset(&mut self) {
        let view = self.window.active_id().and_then(|id| self.views.get(&id));
        let is_shown = matches!(view, Some(View::Latex(view, _)) if view.mode != Mode::Source);
        if !is_shown || self.typesetting.is_running {
            return;
        }
        // Проект читается после паузы в наборе, вместе с ним ждут и страницы.
        let Some(key) = self.settled_papers() else {
            return;
        };
        if self.typesetting.asked.as_ref() == Some(&key) {
            return;
        }
        let Some(material) = self.material() else {
            return;
        };
        let language = self.window.language;
        self.typesetting.asked = Some(key.clone());
        self.typesetting.is_running = true;
        self.jobs.start(TITLE, None, move || {
            let built = ro_export::typeset(&material.source, language);
            let built = built.map(Box::new);
            Report::Typeset(Box::new((
                key,
                built.map_err(|error| error.localize(language)),
            )))
        });
    }

    pub(crate) fn typeset_done(&mut self, key: Key, built: Built) {
        self.typesetting.is_running = false;
        let path = self.window.tab(key.tab).and_then(|tab| tab.source.as_ref());
        let path = path.map(|source| source.path.clone());
        let Some(View::Latex(view, paper)) = self.views.get_mut(&key.tab) else {
            return;
        };
        let mut known = Known {
            tab: key.tab,
            files: Vec::new(),
            remarks: Vec::new(),
            error: None,
        };
        match built {
            Ok(built) => {
                let own = match &path {
                    Some(path) => built.files.iter().position(|file| file == path),
                    None => Some(0),
                };
                let places = built.origins.into_iter().map(|(id, origin)| {
                    let place = PagePlace {
                        file: origin.file,
                        at: origin.at,
                    };
                    (id, place)
                });
                view.set_map(PageMap {
                    places: places.collect(),
                    own,
                });
                *paper = Some(built.document);
                known.files = built.files;
                known.remarks = built.remarks;
            }
            // Прежние страницы остаются: ошибка бывает и посреди набора.
            Err(error) => {
                self.complain(&error);
                known.error = Some(error);
            }
        }
        self.typesetting.known = Some(known);
    }

    /// Включает страницы рядом с исходником или убирает их.
    pub(crate) fn toggle_pages(&mut self) {
        let id = self.window.active_id();
        if let Some(View::Latex(view, _)) = id.and_then(|id| self.views.get_mut(&id)) {
            view.mode = match view.mode {
                Mode::Source => Mode::Split,
                Mode::Split | Mode::Pages => Mode::Source,
            };
        }
    }

    /// Показывает место в исходнике, из которого взят абзац или замечание.
    pub(crate) fn follow_page(&mut self, file: usize, at: usize) {
        let Some(id) = self.window.active_id() else {
            return;
        };
        let own = self.window.tab(id).and_then(|tab| tab.source.as_ref());
        let own = own.map(|source| source.path.clone());
        let known = self.typesetting.known(id);
        let path = known.and_then(|known| known.files.get(file)).cloned();
        if let Some(View::Latex(view, _)) = self.views.get_mut(&id)
            && view.mode == Mode::Pages
        {
            view.mode = Mode::Split;
        }
        match (own, path) {
            // У несохранённого документа файл один.
            (None, _) => self.show_offset(id, at),
            (Some(own), Some(path)) if own == path => self.show_offset(id, at),
            (Some(_), Some(path)) if !path.as_os_str().is_empty() => self.show_file(path, at),
            _ => {}
        }
    }
}
