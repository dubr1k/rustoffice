//! Окно среди других окон: перенос вкладок и переход к файлу, который уже
//! открыт рядом.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};

use egui::ViewportId;
use ro_i18n::Language;
use ro_pdf::{OcrLayer, PagePlace};
use ro_shell::{Tab, TabId, Target, Theme};

use crate::agents::Passage;
use crate::app::App;
use crate::assistant::Talk;
use crate::views::View;
use crate::windows::{Errand, Neighbour};

/// Вкладка в пути между окнами вместе со всем, что к ней относится.
pub(crate) struct Moving {
    tab: Tab,
    view: Option<View>,
    talk: Option<Talk>,
    passage: Passage,
    macros: crate::macros::Kept,
    bond: Option<crate::coediting::Bond>,
    recognized: VecDeque<(Target, PagePlace, OcrLayer)>,
}

impl App {
    /// Просит перенести вкладку. Начатая ячейка входит в документ, а то, что в
    /// него войти не может, остаётся на экране.
    pub(crate) fn ask_to_move(&mut self, id: TabId, to: Option<ViewportId>) {
        let language = self.window.language;
        if to.is_none() && self.window.tabs().len() < 2 {
            return self.complain(language.pick(
                "в окне одна вкладка, переносить её в новое окно незачем",
                "the window has only one tab, there is nothing to separate",
            ));
        }
        if self.writing.contains(&id) || self.closing.contains(&id) {
            return self.complain(language.pick(
                "документ записывается, перенесите вкладку после этого",
                "the document is being saved, move the tab afterwards",
            ));
        }
        if !self.settle(id) {
            return;
        }
        if self.unfinished(id).is_some() {
            self.window.activate(id);
            return self.complain(language.pick(
                "сначала закончите текст в панели свойств: он ещё не вошёл в документ",
                "finish the text in the properties panel first: it is not in the document yet",
            ));
        }
        self.errands.push(Errand::Move(id, to));
    }

    /// Отдаёт вкладку. Черновик остаётся с ней, вопросов не задаёт.
    pub(crate) fn release(&mut self, id: TabId) -> Option<Moving> {
        let tab = self.window.close(id)?;
        let mut view = self.views.remove(&id);
        if let Some(view) = &mut view {
            view.cancel_composition();
        }
        let all = std::mem::take(&mut self.recognized);
        let (recognized, rest) = all.into_iter().partition(|(target, ..)| target.tab == id);
        self.recognized = rest;
        self.wants_focus = true;
        Some(Moving {
            tab,
            view,
            talk: self.assistant.release(id),
            passage: self.agents.release(id),
            macros: self.macros.release(id),
            bond: self.coediting.release(id),
            recognized,
        })
    }

    pub(crate) fn take_in(&mut self, moving: Moving) {
        let id = self.window.accept(moving.tab);
        if let Some(view) = moving.view {
            self.views.insert(id, view);
        }
        if let Some(talk) = moving.talk {
            self.assistant.accept(id, talk);
        }
        self.agents.accept(id, moving.passage);
        self.macros.accept(id, moving.macros);
        if let Some(bond) = moving.bond {
            self.coediting.accept(id, bond);
        }
        self.recognized.extend(moving.recognized);
        self.wants_focus = true;
    }

    /// Открыт ли файл в другом окне.
    pub(crate) fn is_open_elsewhere(&self, path: &Path) -> bool {
        let mut files = self.neighbours.iter().flat_map(|other| &other.files);
        files.any(|file| file == path)
    }

    /// Просит показать файл в том окне, где он открыт.
    pub(crate) fn go_elsewhere(&mut self, path: &Path) {
        let place = self.landing.take().map(|(_, place)| place);
        self.errands.push(Errand::Reveal(path.to_owned(), place));
    }

    pub(crate) fn reveal(&mut self, id: TabId, path: PathBuf, place: Option<String>) {
        self.window.activate(id);
        self.wants_focus = true;
        if let Some(place) = place {
            self.landing = Some((path, place));
            self.land();
        }
    }

    /// Каким это окно видят остальные.
    pub(crate) fn card(&self, id: ViewportId) -> Neighbour {
        let tabs = self.window.tabs();
        let files = tabs.iter().filter_map(|tab| tab.home());
        let empty = self.window.language.pick("Без документов", "No documents");
        let title = self.window.active().map_or(empty, |tab| &tab.name);
        let rest = tabs.len().saturating_sub(1);
        Neighbour {
            id,
            title: match rest {
                0 => title.to_owned(),
                _ => format!("{title} + {rest}"),
            },
            files: files.map(|source| source.path.clone()).collect(),
        }
    }

    pub(crate) fn look(&self) -> (Theme, Language) {
        (self.window.theme, self.window.language)
    }

    pub(crate) fn set_look(&mut self, (theme, language): (Theme, Language)) {
        self.window.theme = theme;
        self.window.language = language;
    }

    /// Ещё решает, закрываться ли: задаёт вопрос, записывает документы или ждёт
    /// поле ввода.
    pub(crate) fn is_deciding(&self) -> bool {
        self.wants_leave
            || self.is_quitting
            || self.is_asking()
            || self.present.is_some()
            || self.is_holding()
    }
}
