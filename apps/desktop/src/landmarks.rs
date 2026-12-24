//! Имена окна, его областей и разделителей для программ экранного доступа.
//!
//! egui создаёт для панелей безымянные контейнеры, а ручкам изменения ширины
//! даёт английскую подпись. Orca в Linux и Экранный диктор в Windows читают
//! дерево AccessKit напрямую, поэтому названия задаются здесь на языке окна.

use egui::accesskit::Role;
use egui::{Context, Ui};
use ro_i18n::{Language, Phrase};

/// Область окна с ролью и названием.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Region {
    role: Role,
    name: Phrase,
}

impl Region {
    pub(crate) const TABS: Self = Self::new(Role::TabList, "Вкладки", "Tabs");
    pub(crate) const TOOLS: Self = Self::new(Role::Toolbar, "Панель инструментов", "Toolbar");
    pub(crate) const FIND: Self = Self::new(Role::Search, "Поиск и замена", "Find and replace");
    pub(crate) const PROOF: Self = Self::new(Role::Toolbar, "Правописание", "Spelling");
    pub(crate) const OFFER: Self = Self::new(Role::Status, "Макросы документа", "Document macros");
    pub(crate) const STATUS: Self = Self::new(Role::Status, "Строка состояния", "Status bar");
    pub(crate) const NOTICE: Self = Self::new(Role::Status, "Сообщение", "Message");
    pub(crate) const ERROR: Self = Self::new(Role::Alert, "Ошибка", "Error");
    pub(crate) const OUTLINE: Self = Self::new(
        Role::Navigation,
        "Навигация по документу",
        "Document navigation",
    );
    pub(crate) const VERSIONS: Self =
        Self::new(Role::Complementary, "История версий", "Version history");
    pub(crate) const INSPECTOR: Self = Self::new(Role::Complementary, "Инспектор", "Inspector");
    pub(crate) const ASSISTANT: Self = Self::new(Role::Complementary, "Помощник", "Assistant");
    pub(crate) const MACROS: Self = Self::new(Role::Complementary, "Код VBA", "VBA code");
    pub(crate) const DOCUMENT: Self = Self::new(Role::Main, "Документ", "Document");
    pub(crate) const START: Self = Self::new(Role::Main, "Начало работы", "Start");

    const fn new(role: Role, russian: &'static str, english: &'static str) -> Self {
        Self {
            role,
            name: Phrase::new(russian, english),
        }
    }

    /// Называет узел `ui`. Вызывается внутри области, без AccessKit ничего не делает.
    pub(crate) fn mark(self, ui: &Ui, language: Language) {
        let name = self.name.get(language);
        ui.ctx().accesskit_node_builder(ui.unique_id(), |node| {
            node.set_role(self.role);
            node.set_label(name);
        });
    }
}

/// Называет ручку изменения ширины боковой панели. `panel` — та же метка,
/// что передана в `Panel::left` или `Panel::right`, `parent` — Ui, в котором
/// панель показана. Так egui 0.38 выводит идентификатор ручки.
pub(crate) fn splitter(parent: &Ui, panel: &str, name: Phrase, language: Language) {
    let handle = parent.scope_id().with(panel).with("__resize");
    parent
        .ctx()
        .accesskit_node_builder(handle, |node| node.set_label(name.get(language)));
}

/// Название окна совпадает с заголовком, который показывает система.
pub(crate) fn window(ctx: &Context, title: &str) {
    ctx.accesskit_node_builder(egui::accesskit_root_id(), |node| node.set_label(title));
}

/// Подписи ручек боковых панелей.
pub(crate) const OUTLINE_WIDTH: Phrase = Phrase::new("Ширина левой панели", "Side panel width");
pub(crate) const INSPECTOR_WIDTH: Phrase = Phrase::new("Ширина инспектора", "Inspector width");
pub(crate) const MACROS_HEIGHT: Phrase = Phrase::new("Высота панели с кодом", "Code panel height");
pub(crate) const ASSISTANT_WIDTH: Phrase = Phrase::new("Ширина помощника", "Assistant width");

pub(crate) const VERSIONS_WIDTH: Phrase =
    Phrase::new("Ширина истории версий", "Version history width");
