use std::sync::Arc;

use ro_calc::Value;
use ro_calc::format::{FormatCode, Rendered};
use ro_i18n::Language;

/// Номер формата в таблице книги. Совпадает с индексом `cellXfs` исходного файла.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    Default,
    serde::Serialize,
    serde::Deserialize,
)]
pub struct StyleId(pub u32);

/// Числовой формат. Код хранится в английской записи.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(from = "String", into = "String")]
pub struct NumberFormat {
    code: Arc<str>,
    parsed: Arc<FormatCode>,
    /// Краткая дата показывается в порядке, принятом в языке пользователя.
    russian: Option<Arc<FormatCode>>,
}

impl From<String> for NumberFormat {
    fn from(code: String) -> Self {
        Self::new(&code)
    }
}

impl From<NumberFormat> for String {
    fn from(format: NumberFormat) -> Self {
        format.code.as_ref().to_owned()
    }
}

impl PartialEq for NumberFormat {
    fn eq(&self, other: &Self) -> bool {
        self.code == other.code
    }
}

impl Default for NumberFormat {
    fn default() -> Self {
        Self::new(Self::GENERAL)
    }
}

impl NumberFormat {
    pub const GENERAL: &'static str = "General";
    /// Встроенные форматы Excel 14 и 22: их вид зависит от языка системы.
    pub const DATE: &'static str = "m/d/yyyy";
    pub const DATE_TIME: &'static str = "m/d/yyyy h:mm";
    pub const TIME: &'static str = "h:mm:ss";

    pub fn new(code: &str) -> Self {
        let russian = match code {
            Self::DATE => Some("dd.mm.yyyy"),
            Self::DATE_TIME => Some("dd.mm.yyyy h:mm"),
            _ => None,
        };
        let parse = |code| Arc::new(FormatCode::parse(code, Language::English));
        Self {
            code: code.into(),
            parsed: parse(code),
            russian: russian.map(parse),
        }
    }

    pub fn code(&self) -> &str {
        &self.code
    }

    pub fn is_general(&self) -> bool {
        self.code.eq_ignore_ascii_case(Self::GENERAL)
    }

    pub fn is_date(&self) -> bool {
        self.parsed.is_date()
    }

    pub fn render(&self, value: &Value, language: Language, date_1904: bool) -> Rendered {
        self.render_on(value, language, date_1904, ro_calc::TextPlatform::default())
    }

    pub(crate) fn render_on(
        &self,
        value: &Value,
        language: Language,
        date_1904: bool,
        platform: ro_calc::TextPlatform,
    ) -> Rendered {
        let code = match (&self.russian, language) {
            (Some(code), Language::Russian) => code,
            _ => &self.parsed,
        };
        code.render_on(value, language, date_1904, platform)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum HorizontalAlign {
    /// Числа справа, текст слева, логические значения и ошибки по центру.
    #[default]
    General,
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum VerticalAlign {
    Top,
    Center,
    #[default]
    Bottom,
}

/// Оформление ячейки.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CellFormat {
    pub number: NumberFormat,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub font: String,
    /// Кегль в пунктах.
    pub size: f64,
    pub color: Option<[u8; 3]>,
    pub fill: Option<[u8; 3]>,
    pub horizontal: HorizontalAlign,
    /// Отступ от края, к которому прижат текст. Действует при выравнивании
    /// влево и вправо.
    #[serde(default)]
    pub indent: u8,
    pub vertical: VerticalAlign,
    pub wrap: bool,
    /// Границы слева, справа, сверху, снизу.
    pub borders: crate::CellBorders,
    /// Закрыта ли ячейка, пока лист защищён.
    pub is_locked: bool,
    /// Прячет ли защищённый лист формулу ячейки.
    pub hides_formula: bool,
    /// Формат, от которого образован этот. Запись в файл сохраняет остальные
    /// свойства исходного, в том числе незнакомые редактору.
    pub origin: Option<StyleId>,
}

impl CellFormat {
    /// Больше отступа Excel не ставит.
    pub const MAX_INDENT: u8 = 250;

    /// Отступ, который виден при этом выравнивании.
    pub fn shown_indent(&self) -> u8 {
        match self.horizontal {
            HorizontalAlign::Left | HorizontalAlign::Right => self.indent,
            HorizontalAlign::General | HorizontalAlign::Center => 0,
        }
    }

    /// Ставит отступ. Тексту без выравнивания и по центру отступать не от чего,
    /// он прижимается влево.
    pub fn set_indent(&mut self, indent: u8) {
        self.indent = indent.min(Self::MAX_INDENT);
        if self.indent > 0 && self.shown_indent() == 0 {
            self.horizontal = HorizontalAlign::Left;
        }
    }
}

impl Default for CellFormat {
    fn default() -> Self {
        Self {
            number: NumberFormat::default(),
            bold: false,
            italic: false,
            underline: false,
            strike: false,
            font: "Calibri".into(),
            size: 11.0,
            color: None,
            fill: None,
            horizontal: HorizontalAlign::default(),
            indent: 0,
            vertical: VerticalAlign::default(),
            wrap: false,
            borders: [None; 4],
            is_locked: true,
            hides_formula: false,
            origin: None,
        }
    }
}
