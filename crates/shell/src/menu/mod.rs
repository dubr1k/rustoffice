//! Общая раскладка системной строки и меню окна. Индексы каталога остаются
//! прежними при перестановке пунктов и смене языка.
use crate::{Command, Window};
use ro_i18n::Phrase;
use std::sync::LazyLock;

mod layout;
#[cfg(test)]
mod tests;

pub struct Layout {
    pub bar: Vec<Menu>,
    pub settings: Menu,
}

pub struct Menu {
    pub title: Phrase,
    pub sections: Vec<Section>,
}

#[derive(Clone)]
pub enum Section {
    Divider,
    Commands {
        title: Option<Phrase>,
        indices: Vec<usize>,
        visibility: Visibility,
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Visibility {
    /// Постоянное место для знакомых команд, даже если они временно недоступны.
    Always,
    /// Показываем только доступные команды и убираем пустой раздел.
    Context,
    /// В экспорте показываем только форматы открытого документа.
    AvailableOnly,
}

pub const TINT_HINT: Phrase = Phrase::new(
    "Цвет панелей меняется вместе с вкладкой. У Writer он синий, у Sheets зелёный, у Slides оранжевый. В контрастной теме оттенки выключены.",
    "Panels follow the active tab. Writer uses blue, Sheets green and Slides orange. High contrast turns tinting off.",
);

pub fn layout() -> &'static Layout {
    static LAYOUT: LazyLock<Layout> = LazyLock::new(layout::build);
    &LAYOUT
}

pub fn checked(command: &Command, state: &Window) -> bool {
    match *command {
        Command::Toggle(panel) => state.panels.shows(panel),
        Command::Focus => state.panels.focus,
        Command::ReviewTools => state.panels.review,
        Command::Discussion => state.panels.discussion,
        Command::Interface(mode) => state.interface == mode,
        Command::FormattingMarks => state.formatting_marks,
        Command::MarkMistakes => state.marks_mistakes,
        Command::ShareWithAgents => state.is_shared,
        Command::RecordMacro => state.is_recording,
        Command::Language(language) => language == state.language,
        Command::Theme(theme) => theme == state.theme,
        Command::EditorTint => state.editor_tint,
        _ => false,
    }
}
