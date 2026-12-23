//! Окно свойств документа: сведения о файле, статистика и скрытые данные.

mod dialog;

use egui::Context;
use ro_documents::OpenDocument;
use ro_i18n::Phrase;
use ro_inspection::{Count, Finding, Rest};
use ro_properties::{Properties, Property};
use ro_session::Revision;
use ro_shell::TabId;
use ro_shell::actions::Action;

use crate::app::App;
use crate::jobs::Report;

const EXAMINE: Phrase = Phrase::new("Проверка документа", "Inspecting the document");

/// Что нашла проверка. Она обходит весь документ, поэтому идёт в фоне.
pub struct Examined {
    tab: TabId,
    revision: Revision,
    counts: Vec<Count>,
    findings: Vec<Finding>,
    rest: Vec<Rest>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Properties,
    Statistics,
    Hidden,
}

/// Открытое окно свойств.
pub struct Details {
    tab: TabId,
    title: String,
    section: Section,
    /// Свойства документа, с которых начата правка.
    known: Properties,
    draft: Vec<(Property, String)>,
    /// Почему документ нельзя менять.
    read_only: Option<Phrase>,
    examined: Option<Examined>,
    /// Находки, отмеченные для удаления.
    chosen: Vec<ro_inspection::Trace>,
}

/// Чего хочет пользователь.
enum Wish {
    /// Записать свойства и закрыть окно.
    Apply,
    /// Удалить отмеченное и показать, что осталось.
    Clean,
    Close,
}

impl Details {
    /// Свойства с учётом набранного.
    fn wanted(&self) -> Properties {
        let mut wanted = self.known.clone();
        for (property, value) in &self.draft {
            wanted.set(*property, value);
        }
        wanted
    }

    fn reset(&mut self, document: &OpenDocument) {
        let known = ro_inspection::properties(document);
        self.known = known.cloned().unwrap_or_default();
        let editable = ro_inspection::editable(document).iter();
        self.draft = editable
            .map(|property| (*property, self.known.get(*property).to_owned()))
            .collect();
    }
}

impl App {
    /// Открывает окно свойств активного документа.
    pub(crate) fn show_properties(&mut self) {
        let Some(id) = self.window.active_id() else {
            return;
        };
        // Набранное в ячейке входит в документ до проверки.
        if !self.settle(id) {
            return;
        }
        let Some(tab) = self.window.tab(id) else {
            return;
        };
        let has_properties = ro_inspection::properties(&tab.document).is_some();
        let mut details = Details {
            tab: id,
            title: tab.name.clone(),
            section: match has_properties {
                true => Section::Properties,
                false => Section::Statistics,
            },
            known: Properties::default(),
            draft: Vec::new(),
            read_only: tab.document.read_only(),
            examined: None,
            chosen: Vec::new(),
        };
        details.reset(&tab.document);
        self.details = Some(details);
        self.examine(id);
    }

    fn examine(&mut self, id: TabId) {
        let Some(tab) = self.window.tab(id) else {
            return;
        };
        let document = tab.document.clone();
        self.jobs.start(EXAMINE, None, move || {
            Report::Examined(Box::new(Examined {
                tab: id,
                revision: document.revision(),
                counts: ro_inspection::statistics(&document),
                findings: ro_inspection::findings(&document),
                rest: ro_inspection::rest(&document),
            }))
        });
    }

    pub(crate) fn examined(&mut self, found: Examined) {
        let tab = self.window.tab(found.tab);
        let is_fresh = tab.is_some_and(|tab| tab.document.revision() == found.revision);
        if let Some(details) = &mut self.details
            && details.tab == found.tab
            && is_fresh
        {
            details.examined = Some(found);
        }
    }

    /// Показывает окно и выполняет выбранное.
    pub(crate) fn show_details(&mut self, ctx: &Context) {
        let Some(details) = &mut self.details else {
            return;
        };
        let Some(wish) = details.show(ctx, &self.shared.kit) else {
            return;
        };
        let id = details.tab;
        // Правка относится к документу, для которого открыто окно.
        let is_same = self.window.active_id() == Some(id);
        match wish {
            Wish::Clean if is_same => {
                let chosen = std::mem::take(&mut details.chosen);
                details.examined = None;
                self.edit(&Action::Clean(chosen));
                if let (Some(details), Some(tab)) = (&mut self.details, self.window.tab(id)) {
                    details.reset(&tab.document);
                }
                self.examine(id);
            }
            Wish::Apply if is_same => {
                let wanted = details.wanted();
                self.details = None;
                self.edit(&Action::Describe(Box::new(wanted)));
            }
            _ => {
                self.details = None;
                self.wants_focus = true;
            }
        }
    }
}
