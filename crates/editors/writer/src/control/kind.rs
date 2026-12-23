//! Виды элементов управления и показ их значений.

use ro_i18n::{Language, Phrase};

use super::ControlValue;
use crate::EditError;
use crate::field::Moment;

#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum ControlKind {
    /// Текст с любым оформлением.
    #[default]
    Rich,
    Text,
    Check(CheckBox),
    /// Список. В открытый можно вписать своё значение.
    List {
        items: Vec<Choice>,
        is_open: bool,
    },
    Date(DateField),
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CheckBox {
    pub is_on: bool,
    pub on: String,
    pub off: String,
}

impl Default for CheckBox {
    fn default() -> Self {
        Self {
            is_on: false,
            on: "☒".into(),
            off: "☐".into(),
        }
    }
}

/// Строка списка: показанный текст и значение для программ.
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct Choice {
    pub text: String,
    pub value: String,
}

impl Choice {
    pub fn new(text: &str) -> Self {
        Self {
            text: text.to_owned(),
            value: text.to_owned(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DateField {
    /// Образец вроде `dd.MM.yyyy`.
    pub pattern: String,
    /// Выбранный день: `2026-12-22`.
    pub day: Option<String>,
}

impl Default for DateField {
    fn default() -> Self {
        Self {
            pattern: "dd.MM.yyyy".into(),
            day: None,
        }
    }
}

/// Вид нового элемента с обычными настройками.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlSort {
    Text,
    Rich,
    Check,
    List,
    Combo,
    Date,
}

impl ControlSort {
    pub const ALL: [Self; 6] = [
        Self::Text,
        Self::Rich,
        Self::Check,
        Self::List,
        Self::Combo,
        Self::Date,
    ];

    pub fn kind(self) -> ControlKind {
        match self {
            Self::Text => ControlKind::Text,
            Self::Rich => ControlKind::Rich,
            Self::Check => ControlKind::Check(CheckBox::default()),
            Self::List | Self::Combo => ControlKind::List {
                items: Vec::new(),
                is_open: self == Self::Combo,
            },
            Self::Date => ControlKind::Date(DateField::default()),
        }
    }
}

const MAX_CHOICES: usize = 1000;
const MAX_TEXT: usize = 255;

fn refusal(ru: &'static str, en: &'static str) -> EditError {
    EditError::Structure(Phrase::new(ru, en))
}

impl ControlKind {
    pub fn title(&self) -> Phrase {
        match self {
            Self::Rich => Phrase::new("Форматированный текст", "Rich text"),
            Self::Text => Phrase::new("Текст", "Text"),
            Self::Check(_) => Phrase::new("Флажок", "Check box"),
            Self::List { is_open: false, .. } => Phrase::new("Список", "Drop-down list"),
            Self::List { is_open: true, .. } => Phrase::new("Поле со списком", "Combo box"),
            Self::Date(_) => Phrase::new("Дата", "Date"),
        }
    }

    /// Правят ли значение прямо в тексте.
    pub fn is_text(&self) -> bool {
        matches!(self, Self::Rich | Self::Text)
    }

    /// Подсказка нового элемента. У флажка её нет.
    pub(super) fn prompt(&self, language: Language) -> Option<String> {
        let prompt = match self {
            Self::Rich | Self::Text => language.pick("Введите текст", "Enter text"),
            Self::List { .. } => language.pick("Выберите значение", "Choose an item"),
            Self::Date(_) => language.pick("Выберите дату", "Choose a date"),
            Self::Check(_) => return None,
        };
        Some(prompt.to_owned())
    }

    pub(super) fn check(&self) -> Result<(), EditError> {
        let is_text = |text: &str| {
            let is_short = text.chars().count() <= MAX_TEXT;
            !text.is_empty() && is_short && !text.contains(char::is_control)
        };
        match self {
            Self::Rich | Self::Text => Ok(()),
            Self::Check(own) => match own.on.chars().count() == 1
                && own.off.chars().count() == 1
                && own.on != own.off
            {
                true => Ok(()),
                false => Err(refusal(
                    "у флажка должны быть два разных знака",
                    "a check box needs two different symbols",
                )),
            },
            Self::Date(own) => match is_text(&own.pattern) {
                true => Ok(()),
                false => Err(refusal(
                    "укажите образец даты, например dd.MM.yyyy",
                    "set a date pattern such as yyyy-MM-dd",
                )),
            },
            Self::List { items, .. } => {
                let is_known = items.iter().all(|item| is_text(&item.text));
                let mut names: Vec<&str> = items.iter().map(|item| item.text.as_str()).collect();
                names.sort_unstable();
                names.dedup();
                match is_known && names.len() == items.len() && items.len() <= MAX_CHOICES {
                    true => Ok(()),
                    false => Err(refusal(
                        "строки списка не пусты и не повторяются, их не больше 1000",
                        "list items are not empty, do not repeat, and there are at most 1,000",
                    )),
                }
            }
        }
    }

    /// Вид с новым значением и текст для показа. `None` — снова подсказка.
    pub(super) fn filled(
        &self,
        value: &ControlValue,
        language: Language,
    ) -> Result<(Self, Option<String>), EditError> {
        let mut kind = self.clone();
        let text = match (&mut kind, value) {
            (Self::Check(own), ControlValue::Check(is_on)) => {
                own.is_on = *is_on;
                Some(if own.is_on { &own.on } else { &own.off }.clone())
            }
            (Self::Check(own), ControlValue::Empty) => {
                own.is_on = false;
                Some(own.off.clone())
            }
            (Self::Check(_), ControlValue::Text(_)) => {
                return Err(refusal(
                    "значение флажка — true или false",
                    "a check box takes true or false",
                ));
            }
            (_, ControlValue::Check(_)) => {
                return Err(refusal(
                    "true и false принимает только флажок",
                    "only a check box takes true or false",
                ));
            }
            (Self::Date(own), ControlValue::Empty) => {
                own.day = None;
                None
            }
            (_, ControlValue::Empty) => None,
            (Self::Rich, ControlValue::Text(text)) => Some(text.replace("\r\n", "\n")),
            (Self::Text, ControlValue::Text(text)) => {
                Some(text.replace("\r\n", " ").replace(['\n', '\r'], " "))
            }
            (Self::List { items, is_open }, ControlValue::Text(text)) => {
                let text = text.trim();
                let wanted = text.to_lowercase();
                let known = items.iter().find(|item| {
                    item.text.to_lowercase() == wanted || item.value.to_lowercase() == wanted
                });
                match known {
                    Some(item) => Some(item.text.clone()),
                    None if *is_open && !text.contains(char::is_control) => Some(text.to_owned()),
                    None => {
                        return Err(refusal(
                            "такого значения нет в списке элемента",
                            "the control's list has no such item",
                        ));
                    }
                }
            }
            (Self::Date(own), ControlValue::Text(text)) => {
                let day = Moment::parse(text.trim()).ok_or_else(|| {
                    refusal(
                        "дата записывается как 2026-12-22",
                        "write the date as 2026-12-22",
                    )
                })?;
                own.day = Some(day.format("yyyy-MM-dd", Language::English));
                Some(day.format(&own.pattern, language))
            }
        };
        Ok((kind, text.filter(|text| !text.is_empty())))
    }
}
