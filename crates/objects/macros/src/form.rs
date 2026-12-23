//! Форма: окно с элементами управления.

use ro_i18n::Phrase;

/// Размеры и положение в пунктах от левого верхнего угла владельца.
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Placement {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Form {
    pub caption: String,
    pub width: f64,
    pub height: f64,
    /// Цвет фона, RGB.
    pub background: Option<[u8; 3]>,
    pub controls: Vec<Control>,
    /// Часть элементов прочитать не удалось.
    pub is_damaged: bool,
}

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Font {
    pub name: String,
    /// Кегль в пунктах.
    pub size: f64,
    pub is_bold: bool,
    pub is_italic: bool,
    pub is_underlined: bool,
}

/// Элемент формы вместе с вложенными.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Control {
    pub name: String,
    pub kind: ControlKind,
    pub placement: Placement,
    /// Надпись на элементе.
    pub caption: String,
    /// Начальное значение: текст поля или состояние флажка.
    pub value: String,
    pub tip: String,
    pub tag: String,
    /// Группа переключателей.
    pub group: String,
    /// Откуда берётся значение и список: адреса ячеек.
    pub source: String,
    pub rows: String,
    pub tab_index: i16,
    pub is_visible: bool,
    pub is_enabled: bool,
    pub is_locked: bool,
    /// Нажимается по Enter.
    pub is_default: bool,
    /// Нажимается по Esc.
    pub is_cancel: bool,
    /// В поле можно ввести несколько строк.
    pub is_multiline: bool,
    pub password: Option<char>,
    /// Наибольшая длина текста. Ноль — любая.
    pub limit: u32,
    /// Столбцы списка. Из `bound`, считая с единицы, берётся значение.
    pub columns: u16,
    pub bound: u16,
    /// Ширина столбцов. `None` — её выбирает программа.
    pub widths: Vec<Option<f64>>,
    /// В списке выбирают несколько строк.
    pub is_multiple: bool,
    /// В поле со списком нельзя набрать своё.
    pub is_strict: bool,
    /// Наименьшее и наибольшее значение полосы прокрутки и счётчика.
    pub range: Option<[i32; 2]>,
    pub position: i32,
    /// Малый и большой шаг.
    pub steps: [i32; 2],
    pub background: Option<[u8; 3]>,
    pub color: Option<[u8; 3]>,
    pub font: Font,
    /// Подписи вкладок.
    pub tabs: Vec<String>,
    pub children: Vec<Control>,
}

impl Default for Control {
    fn default() -> Self {
        Self {
            name: String::new(),
            kind: ControlKind::Unknown,
            placement: Placement::default(),
            caption: String::new(),
            value: String::new(),
            tip: String::new(),
            tag: String::new(),
            group: String::new(),
            source: String::new(),
            rows: String::new(),
            tab_index: -1,
            is_visible: true,
            is_enabled: true,
            is_locked: false,
            is_default: false,
            is_cancel: false,
            is_multiline: false,
            password: None,
            limit: 0,
            columns: 1,
            bound: 1,
            widths: Vec::new(),
            is_multiple: false,
            is_strict: false,
            range: None,
            position: 0,
            steps: [1, 1],
            background: None,
            color: None,
            font: Font::default(),
            tabs: Vec::new(),
            children: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ControlKind {
    Label,
    TextBox,
    ComboBox,
    ListBox,
    CheckBox,
    OptionButton,
    ToggleButton,
    CommandButton,
    Frame,
    MultiPage,
    Page,
    TabStrip,
    ScrollBar,
    SpinButton,
    Image,
    /// Элемент чужой библиотеки. Он не загружается.
    Unknown,
}

impl ControlKind {
    /// Имя типа, как его пишут в коде.
    pub fn id(self) -> &'static str {
        match self {
            Self::Label => "Label",
            Self::TextBox => "TextBox",
            Self::ComboBox => "ComboBox",
            Self::ListBox => "ListBox",
            Self::CheckBox => "CheckBox",
            Self::OptionButton => "OptionButton",
            Self::ToggleButton => "ToggleButton",
            Self::CommandButton => "CommandButton",
            Self::Frame => "Frame",
            Self::MultiPage => "MultiPage",
            Self::Page => "Page",
            Self::TabStrip => "TabStrip",
            Self::ScrollBar => "ScrollBar",
            Self::SpinButton => "SpinButton",
            Self::Image => "Image",
            Self::Unknown => "Control",
        }
    }

    pub fn name(self) -> Phrase {
        match self {
            Self::Label => Phrase::new("надпись", "label"),
            Self::TextBox => Phrase::new("поле ввода", "text box"),
            Self::ComboBox => Phrase::new("поле со списком", "combo box"),
            Self::ListBox => Phrase::new("список", "list box"),
            Self::CheckBox => Phrase::new("флажок", "check box"),
            Self::OptionButton => Phrase::new("переключатель", "option button"),
            Self::ToggleButton => Phrase::new("выключатель", "toggle button"),
            Self::CommandButton => Phrase::new("кнопка", "button"),
            Self::Frame => Phrase::new("рамка", "frame"),
            Self::MultiPage => Phrase::new("набор страниц", "multi-page"),
            Self::Page => Phrase::new("страница", "page"),
            Self::TabStrip => Phrase::new("вкладки", "tab strip"),
            Self::ScrollBar => Phrase::new("полоса прокрутки", "scroll bar"),
            Self::SpinButton => Phrase::new("счётчик", "spin button"),
            Self::Image => Phrase::new("рисунок", "image"),
            Self::Unknown => Phrase::new(
                "элемент сторонней библиотеки",
                "a control of a third-party library",
            ),
        }
    }
}

impl Control {
    /// Элемент и всё вложенное в него.
    pub fn walk<'a>(&'a self, visit: &mut impl FnMut(&'a Control)) {
        visit(self);
        for child in &self.children {
            child.walk(visit);
        }
    }
}

impl Form {
    pub fn walk<'a>(&'a self, visit: &mut impl FnMut(&'a Control)) {
        for control in &self.controls {
            control.walk(visit);
        }
    }
}
