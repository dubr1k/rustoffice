/// Расположение команд, общее для всех редакторов.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Interface {
    #[default]
    Compact,
    Standard,
    Ribbon,
}

impl Interface {
    pub const ALL: [Self; 3] = [Self::Compact, Self::Standard, Self::Ribbon];

    pub fn id(self) -> &'static str {
        match self {
            Self::Compact => "compact",
            Self::Standard => "standard",
            Self::Ribbon => "ribbon",
        }
    }

    pub fn from_id(id: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|mode| mode.id() == id)
            .unwrap_or_default()
    }
}

/// Тема окна. На содержимое документа и печать не влияет.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Theme {
    /// Следует за настройкой ОС.
    #[default]
    System,
    Light,
    Dark,
    Contrast,
}

impl Theme {
    pub const ALL: [Self; 4] = [Self::System, Self::Light, Self::Dark, Self::Contrast];

    pub fn id(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
            Self::Contrast => "contrast",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|theme| theme.id() == id)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Panel {
    Outline,
    Inspector,
    Assistant,
    /// Код VBA под документом.
    Macros,
}

/// Открытые боковые панели. Режим фокусировки скрывает их, не забывая.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Panels {
    pub outline: bool,
    pub inspector: bool,
    pub assistant: bool,
    /// Временно занимает правую панель, сохраняя выбор инспектора и помощника.
    pub versions: bool,
    /// Верхняя панель рецензирования не включает запись в документ сама.
    pub review: bool,
    pub discussion: bool,
    pub macros: bool,
    pub focus: bool,
}

impl Default for Panels {
    fn default() -> Self {
        Self {
            outline: true,
            inspector: true,
            assistant: false,
            versions: false,
            review: false,
            discussion: false,
            macros: false,
            focus: false,
        }
    }
}

impl Panels {
    pub fn show_inspector(&mut self) {
        self.focus = false;
        self.versions = false;
        self.discussion = false;
        self.assistant = false;
        self.inspector = true;
    }

    pub fn toggle(&mut self, panel: Panel) {
        if (self.versions || self.discussion)
            && matches!(panel, Panel::Inspector | Panel::Assistant)
        {
            self.versions = false;
            self.discussion = false;
            self.focus = false;
            self.inspector = panel == Panel::Inspector;
            self.assistant = panel == Panel::Assistant;
            return;
        }
        // Вызов панели важнее фокусировки.
        if self.focus {
            self.focus = false;
            *self.flag(panel) = true;
        } else {
            *self.flag(panel) ^= true;
        }
        // Справа помещается одна панель.
        match panel {
            Panel::Inspector if self.inspector => self.assistant = false,
            Panel::Assistant if self.assistant => self.inspector = false,
            _ => {}
        }
    }

    pub fn shows(&self, panel: Panel) -> bool {
        let mut copy = *self;
        !self.focus
            && !((self.versions || self.discussion)
                && matches!(panel, Panel::Inspector | Panel::Assistant))
            && *copy.flag(panel)
    }

    fn flag(&mut self, panel: Panel) -> &mut bool {
        match panel {
            Panel::Outline => &mut self.outline,
            Panel::Inspector => &mut self.inspector,
            Panel::Assistant => &mut self.assistant,
            Panel::Macros => &mut self.macros,
        }
    }
}
