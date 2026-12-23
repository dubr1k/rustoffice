//! Поля формы и их места на страницах.

use std::fmt;

use ro_i18n::Phrase;

use crate::{Document, EditError, Rect};

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub struct FieldId(pub u32);

impl fmt::Display for FieldId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "f{}", self.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldKind {
    Text {
        is_multiline: bool,
        /// Наибольшее число символов.
        limit: Option<usize>,
    },
    /// Флажок. Значение — имя включённого состояния или пусто.
    Check,
    /// Переключатель из нескольких кнопок. `can_clear` — можно выключить все.
    Radio {
        can_clear: bool,
    },
    Choice {
        /// Список на странице, иначе раскрывающийся.
        is_list: bool,
        /// Можно ввести своё значение.
        can_type: bool,
        is_multiple: bool,
    },
    Button,
    Signature,
}

/// Вариант списка или состояние кнопки.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldOption {
    /// Записывается в файл.
    pub value: String,
    /// Видно человеку.
    pub label: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Field {
    pub id: FieldId,
    /// Полное имя с именами групп через точку.
    pub name: String,
    /// Пояснение для человека.
    pub hint: String,
    pub kind: FieldKind,
    pub options: Vec<FieldOption>,
    /// Текст, состояние кнопки или выбранные варианты. Пусто — не заполнено.
    pub value: Vec<String>,
    pub is_required: bool,
    /// Почему поле нельзя заполнить.
    pub locked: Option<Phrase>,
    /// Номер объекта в файле.
    pub origin: Option<(u32, u16)>,
}

/// Место поля на странице. У переключателя их несколько.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Widget {
    pub field: FieldId,
    /// Состояние, которое включает эта кнопка.
    pub state: Option<String>,
    pub rect: Rect,
    /// Четверти поворота текста по часовой стрелке.
    pub turns: u8,
    /// Скрытое место тоже заполняется, но на экране его нет.
    pub is_shown: bool,
    pub origin: Option<(u32, u16)>,
}

impl Field {
    /// Подпись для человека: пояснение или имя.
    pub fn title(&self) -> &str {
        match self.hint.trim() {
            "" => &self.name,
            hint => hint,
        }
    }

    /// Значение так, как его видит человек.
    pub fn text(&self) -> String {
        let label = |value: &String| self.label(value).to_owned();
        self.value.iter().map(label).collect::<Vec<_>>().join(", ")
    }

    pub fn label<'a>(&'a self, value: &'a str) -> &'a str {
        let mut options = self.options.iter();
        let known = options.find(|option| option.value == value);
        known.map_or(value, |option| &option.label)
    }

    pub fn is_on(&self, state: Option<&str>) -> bool {
        state.is_some_and(|state| self.value.iter().any(|value| value == state))
    }

    /// Значение после нажатия кнопки. `None` — нажатие ничего не меняет.
    pub fn pressed(&self, state: &str) -> Option<Vec<String>> {
        let is_on = self.is_on(Some(state));
        match self.kind {
            FieldKind::Check | FieldKind::Radio { can_clear: true } if is_on => Some(Vec::new()),
            FieldKind::Check | FieldKind::Radio { .. } if !is_on => Some(vec![state.to_owned()]),
            _ => None,
        }
    }

    /// Проверяет значение и приводит его к виду из файла: варианты можно
    /// назвать и подписью.
    pub fn accept(&self, value: Vec<String>) -> Result<Vec<String>, EditError> {
        if let Some(reason) = self.locked {
            return Err(EditError::LockedField(reason));
        }
        let value = value.into_iter().filter(|part| !part.is_empty());
        let line = |part: String| part.replace("\r\n", "\n").replace('\r', "\n");
        let mut value: Vec<String> = value.map(line).collect();
        let (count, is_open) = match self.kind {
            FieldKind::Text {
                is_multiline,
                limit,
            } => {
                let text = value.first().map_or("", String::as_str);
                if !is_multiline && text.contains(['\n', '\r']) {
                    return Err(EditError::OneLineField);
                }
                if let Some(limit) = limit.filter(|limit| text.chars().count() > *limit) {
                    return Err(EditError::LongField(limit));
                }
                (1, true)
            }
            FieldKind::Choice {
                can_type,
                is_multiple,
                ..
            } => (if is_multiple { usize::MAX } else { 1 }, can_type),
            _ => (1, false),
        };
        if value.len() > count {
            return Err(EditError::SingleField);
        }
        for part in &mut value {
            let by_value = self.options.iter().find(|option| option.value == *part);
            let by_label = || self.options.iter().find(|option| option.label == *part);
            match by_value.or_else(by_label) {
                Some(known) => part.clone_from(&known.value),
                None if is_open => {}
                None => return Err(EditError::UnknownOption(part.clone())),
            }
        }
        if value.is_empty() && self.kind == (FieldKind::Radio { can_clear: false }) {
            let is_same = self.value.is_empty();
            return is_same.then_some(value).ok_or(EditError::NeedsOption);
        }
        // Порядок выбора в файле — порядок вариантов.
        let place = |value: &String| self.options.iter().position(|one| one.value == *value);
        value.sort_by_key(place);
        value.dedup();
        for part in &value {
            if let Some(symbol) = ro_lettering::missing(self.label(part))
                && !matches!(self.kind, FieldKind::Check | FieldKind::Radio { .. })
            {
                return Err(EditError::NoSymbol(symbol));
            }
        }
        Ok(value)
    }
}

impl Document {
    pub fn field(&self, id: FieldId) -> Option<&Field> {
        let known = self.fields.binary_search_by_key(&id, |field| field.id);
        known.ok().map(|at| &self.fields[at])
    }

    /// Места поля: номер страницы с нуля и место на ней.
    pub fn widgets(&self, id: FieldId) -> impl Iterator<Item = (usize, &Widget)> {
        let pages = self.pages.iter().enumerate();
        let all = pages.flat_map(|(at, page)| page.widgets.iter().map(move |known| (at, known)));
        all.filter(move |(_, widget)| widget.field == id)
    }
}
