//! Ответы о содержимом документа.

use std::borrow::Cow;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// Адресуемая часть документа: абзац, ячейка, фигура, строка или фрагмент.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub at: String,
    pub kind: Cow<'static, str>,
    /// В обзоре текста может не быть.
    #[serde(default)]
    pub text: String,
    /// Свойства, которые есть только у этого вида.
    #[serde(flatten)]
    pub details: Map<String, Value>,
}

impl Item {
    pub fn new(at: impl Into<String>, kind: &'static str, text: impl Into<String>) -> Self {
        Self {
            at: at.into(),
            kind: kind.into(),
            text: text.into(),
            details: Map::new(),
        }
    }

    pub(crate) fn with(mut self, name: &str, value: impl Into<Value>) -> Self {
        self.details.insert(name.to_owned(), value.into());
        self
    }

    pub(crate) fn maybe(self, name: &str, value: Option<impl Into<Value>>) -> Self {
        match value {
            Some(value) => self.with(name, value),
            None => self,
        }
    }

    /// Размер элемента в JSON. По нему считается предел ответа.
    pub fn weight(&self) -> usize {
        serde_json::to_string(self).map_or(0, |text| text.len() + 1)
    }
}

/// Краткое устройство документа.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Overview {
    /// Количество объектов каждого вида.
    pub counts: Map<String, Value>,
    /// Заголовки, листы, слайды, страницы и задачи.
    pub outline: Vec<Item>,
}

/// Что изменила операция.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Change {
    /// Номер операции в запросе. У следствий, например пересчитанных ячеек,
    /// его нет.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub edit: Option<usize>,
    pub at: String,
    /// Адрес того же объекта в записанной копии, если он стал другим.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub copy_at: Option<String>,
    /// Место распознанной строки на странице. По нему её можно выделить в
    /// том же запросе.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rect: Option<[f64; 4]>,
    pub before: String,
    pub after: String,
    /// Что в этой правке стоит проверить человеку.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub doubts: Vec<String>,
}
