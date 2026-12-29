use ro_documents::OpenDocument;
use ro_i18n::{Language, Localize, localized_error};

use crate::actions::{self, Action};
use crate::{Panels, Source, Tab, TabId, Target, Theme};

/// Все вкладки одного окна.
#[derive(Default)]
pub struct Window {
    tabs: Vec<Tab>,
    active: Option<TabId>,
    next: u64,
    pub panels: Panels,
    pub theme: Theme,
    /// Цвет панелей следует за активной вкладкой независимо от темы.
    pub editor_tint: bool,
    pub interface: crate::Interface,
    pub formatting_marks: bool,
    /// Подчёркиваются ли ошибки правописания.
    pub marks_mistakes: bool,
    /// Активная вкладка открыта внешним агентам.
    pub is_shared: bool,
    /// Действия в активной вкладке записываются в макрос.
    pub is_recording: bool,
    pub language: Language,
}

/// Почему результат фоновой работы не применён.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lost {
    /// Вкладка закрыта.
    Closed,
    /// Документ изменился, результат нужно получить заново.
    Outdated,
}

impl Localize for Lost {
    fn localize(&self, language: Language) -> String {
        let text = match self {
            Self::Closed => language.pick("документ уже закрыт", "the document is already closed"),
            Self::Outdated => language.pick(
                "документ изменился, результат нужно получить заново",
                "the document has changed, the result must be requested again",
            ),
        };
        text.to_owned()
    }
}

localized_error!(Lost);

impl Window {
    pub fn new(language: Language) -> Self {
        Self {
            language,
            ..Self::default()
        }
    }

    /// Нумерует вкладки отдельно от других окон программы: вкладку можно
    /// перенести, и её номер не должен совпасть с чужим.
    pub fn numbered(mut self, window: u64) -> Self {
        self.next = window << 32;
        self
    }

    pub fn tabs(&self) -> &[Tab] {
        &self.tabs
    }

    pub fn active_id(&self) -> Option<TabId> {
        self.active
    }

    pub fn tints_panels(&self) -> bool {
        self.editor_tint && self.theme != Theme::Contrast && !self.panels.focus
    }

    pub fn tab(&self, id: TabId) -> Option<&Tab> {
        self.tabs.iter().find(|tab| tab.id == id)
    }

    pub fn tab_mut(&mut self, id: TabId) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|tab| tab.id == id)
    }

    pub fn active(&self) -> Option<&Tab> {
        self.tab(self.active?)
    }

    pub fn active_mut(&mut self) -> Option<&mut Tab> {
        self.tab_mut(self.active?)
    }

    /// Открывает документ рядом с активной вкладкой и переходит к нему.
    pub fn open(
        &mut self,
        name: impl Into<String>,
        source: Option<Source>,
        document: OpenDocument,
    ) -> TabId {
        self.next += 1;
        self.accept(Tab::new(TabId(self.next), name.into(), source, document))
    }

    /// Ставит вкладку из другого окна рядом с активной и переходит к ней.
    pub fn accept(&mut self, tab: Tab) -> TabId {
        let id = tab.id;
        let place = self.position().map_or(self.tabs.len(), |index| index + 1);
        self.tabs.insert(place, tab);
        self.active = Some(id);
        id
    }

    /// Вкладка, в которой уже открыт этот файл.
    pub fn find(&self, path: &std::path::Path) -> Option<TabId> {
        let is_same = |tab: &&Tab| tab.home().is_some_and(|source| source.path == path);
        self.tabs.iter().find(is_same).map(|tab| tab.id)
    }

    /// Закрывает вкладку вместе с правками. О них спрашивает вызывающий.
    pub fn close(&mut self, id: TabId) -> Option<Tab> {
        let index = self.tabs.iter().position(|tab| tab.id == id)?;
        let tab = self.tabs.remove(index);
        if self.active == Some(id) {
            let near = self.tabs.get(index).or_else(|| self.tabs.last());
            self.active = near.map(|tab| tab.id);
        }
        Some(tab)
    }

    pub fn activate(&mut self, id: TabId) {
        if self.tab(id).is_some() {
            self.active = Some(id);
        }
    }

    /// Переходит на `step` вкладок вперёд или назад по кругу.
    pub fn cycle(&mut self, step: isize) {
        if let Some(index) = self.position() {
            let count = self.tabs.len() as isize;
            let next = (index as isize + step).rem_euclid(count);
            self.active = Some(self.tabs[next as usize].id);
        }
    }

    pub fn reorder(&mut self, id: TabId, place: usize) {
        if let Some(index) = self.tabs.iter().position(|tab| tab.id == id) {
            let tab = self.tabs.remove(index);
            self.tabs.insert(place.min(self.tabs.len()), tab);
        }
    }

    fn position(&self) -> Option<usize> {
        let active = self.active?;
        self.tabs.iter().position(|tab| tab.id == active)
    }

    /// Выполняет действие в активном документе.
    pub fn run(&mut self, action: &Action) -> Result<(), String> {
        self.run_as(action, "")
    }

    pub fn run_as(&mut self, action: &Action, author: &str) -> Result<(), String> {
        let language = self.language;
        match self.active_mut() {
            Some(tab) => actions::run_as(&mut tab.document, action, language, None, author),
            None => Ok(()),
        }
    }

    pub fn can_run(&self, action: &Action) -> bool {
        let tab = self.active();
        tab.is_some_and(|tab| actions::is_available(&tab.document, action))
    }

    /// Документ, для которого выполнялась фоновая работа. Активная вкладка
    /// роли не играет: за это время пользователь мог уйти в другую.
    pub fn resolve(&mut self, target: &Target) -> Result<&mut Tab, Lost> {
        let tab = self.tab_mut(target.tab).ok_or(Lost::Closed)?;
        if tab.document.id() != target.document {
            return Err(Lost::Closed);
        }
        if tab.document.revision() != target.revision {
            return Err(Lost::Outdated);
        }
        Ok(tab)
    }

    pub fn has_unsaved(&self) -> bool {
        self.tabs.iter().any(|tab| tab.document.is_dirty())
    }
}
