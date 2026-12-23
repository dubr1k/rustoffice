//! Значения с полями: сущности и числа с собственным форматом.
//!
//! Ячейка хранит обычное значение, а поля и формат лежат рядом в [`Annotation`].
//! Поэтому сортировка, диаграммы и запись файла работают с ней как с обычной.

use std::collections::HashMap;
use std::sync::Arc;

use crate::format::FormatCode;
use crate::value::{ErrorKind, Value};

/// Excel принимает имена полей до 255 знаков.
const MAX_NAME: usize = 255;
/// Сущность внутри сущности. Предел защищает стек при разборе цепочек.
const MAX_DEPTH: u32 = 64;
/// Число значений вместе со вложенными: одна сущность может повторяться в
/// полях другой, и без предела обход рос бы как степень двойки.
const MAX_WEIGHT: usize = 100_000;

/// Формат, который значение приносит с собой.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(from = "Arc<str>", into = "Arc<str>")]
pub struct ValueFormat {
    pub code: Arc<str>,
    pub parsed: Arc<FormatCode>,
}

impl ValueFormat {
    pub fn new(code: &str, parsed: FormatCode) -> Self {
        Self {
            code: code.into(),
            parsed: Arc::new(parsed),
        }
    }
}

impl From<Arc<str>> for ValueFormat {
    fn from(code: Arc<str>) -> Self {
        let parsed = FormatCode::parse(&code, ro_i18n::Language::English);
        Self::new(&code, parsed)
    }
}

impl From<ValueFormat> for Arc<str> {
    fn from(format: ValueFormat) -> Self {
        format.code
    }
}

impl PartialEq for ValueFormat {
    fn eq(&self, other: &Self) -> bool {
        self.code == other.code
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Rich {
    /// Значение без дополнений. У сущности это её текст.
    plain: Value,
    entity: bool,
    format: Option<ValueFormat>,
    fields: Vec<(Arc<str>, Value)>,
    /// Номер записи `vm` в исходном файле.
    origin: Option<u32>,
    depth: u32,
    weight: usize,
}

impl Rich {
    /// Сущность с текстом для показа.
    pub fn entity(text: Arc<str>) -> Self {
        Self {
            entity: true,
            ..Self::primitive(Value::Text(text))
        }
    }

    /// Обычное значение, к которому можно добавить формат и поля.
    pub fn primitive(value: Value) -> Self {
        Self {
            plain: value.plain(),
            entity: false,
            format: None,
            fields: Vec::new(),
            origin: None,
            depth: 1,
            weight: 1,
        }
    }

    /// Имена не различают регистр. Повтор заменяет прежнее значение.
    pub fn with_fields(
        mut self,
        fields: impl IntoIterator<Item = (Arc<str>, Value)>,
    ) -> Result<Self, ErrorKind> {
        let mut known: HashMap<String, usize> = HashMap::new();
        self.fields.clear();
        (self.depth, self.weight) = (1, 1);
        for (name, value) in fields {
            if name.is_empty() || name.chars().count() > MAX_NAME {
                return Err(ErrorKind::Value);
            }
            let (depth, weight) = measure(&value);
            self.depth = self.depth.max(depth + 1);
            self.weight = self.weight.saturating_add(weight);
            if self.depth > MAX_DEPTH || self.weight > MAX_WEIGHT {
                return Err(ErrorKind::Value);
            }
            let next = self.fields.len();
            let at = *known.entry(name.to_lowercase()).or_insert(next);
            match self.fields.get_mut(at) {
                Some(field) => field.1 = value,
                None => self.fields.push((name, value)),
            }
        }
        Ok(self)
    }

    pub fn with_format(mut self, format: Option<ValueFormat>) -> Self {
        self.format = format;
        self.origin = None;
        self
    }

    pub fn from_file(mut self, origin: u32) -> Self {
        self.origin = Some(origin);
        self
    }

    pub fn plain(&self) -> &Value {
        &self.plain
    }

    pub fn is_entity(&self) -> bool {
        self.entity
    }

    pub fn format(&self) -> Option<&ValueFormat> {
        self.format.as_ref()
    }

    pub fn fields(&self) -> &[(Arc<str>, Value)] {
        &self.fields
    }

    pub fn field(&self, name: &str) -> Option<&Value> {
        let wanted = name.trim().to_lowercase();
        let mut fields = self.fields.iter();
        let found = fields.find(|(known, _)| known.to_lowercase() == wanted);
        found.map(|(_, value)| value)
    }

    pub fn origin(&self) -> Option<u32> {
        self.origin
    }

    /// Нечего хранить рядом с обычным значением.
    fn is_plain(&self) -> bool {
        !self.entity && self.format.is_none() && self.fields.is_empty() && self.origin.is_none()
    }
}

fn measure(value: &Value) -> (u32, usize) {
    match value {
        Value::Rich(rich) => (rich.depth, rich.weight),
        Value::Array(array) => array.cells().iter().map(measure).fold(
            (0, 1),
            |(depth, weight): (u32, usize), (inner, more)| {
                (depth.max(inner), weight.saturating_add(more))
            },
        ),
        _ => (0, 1),
    }
}

impl Value {
    /// Значение без полей и формата.
    pub fn plain(self) -> Self {
        match self {
            Self::Rich(rich) => rich.plain.clone(),
            Self::Array(array)
                if array
                    .cells()
                    .iter()
                    .any(|cell| matches!(cell, Self::Rich(_))) =>
            {
                Self::array(array.map(|cell| cell.clone().plain()))
            }
            other => other,
        }
    }

    /// Число или текст без своего формата и полей. Сущность остаётся собой.
    pub(crate) fn bare(&self) -> &Self {
        match self {
            Self::Rich(rich) if !rich.entity => &rich.plain,
            other => other,
        }
    }

    /// Значение с полями или обычное, если добавить к нему нечего. Ошибка
    /// остаётся ошибкой: её должны видеть ЕСЛИОШИБКА и операторы.
    pub(crate) fn rich(rich: Rich) -> Self {
        match &rich.plain {
            _ if rich.is_plain() => rich.plain,
            Self::Error(kind) => Self::Error(*kind),
            _ => Self::Rich(Arc::new(rich)),
        }
    }
}

/// То, что хранится рядом с обычным значением ячейки.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Annotation {
    Rich(Arc<Rich>),
    /// Чтение японского текста, которое возвращает PHONETIC.
    Reading(Arc<str>),
}

/// Делит итог формулы на обычное значение и дополнение к нему.
pub(crate) fn split(value: Value) -> (Value, Option<Arc<Annotation>>) {
    match value {
        Value::Rich(rich) => (rich.plain.clone(), Some(Arc::new(Annotation::Rich(rich)))),
        other => (other, None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_field_keeps_the_last_value() {
        let fields = [("Цена", 1.0), ("Вес", 2.0), ("цена", 3.0)];
        let fields = fields.map(|(name, value)| (Arc::from(name), Value::Number(value)));
        let rich = Rich::entity("Яблоко".into()).with_fields(fields).unwrap();
        assert_eq!(rich.fields().len(), 2);
        assert_eq!(rich.field("ЦЕНА"), Some(&Value::Number(3.0)));
        assert_eq!(rich.field("Цвет"), None);
    }

    #[test]
    fn nesting_is_limited() {
        let mut value = Value::Number(1.0);
        let mut levels = 0;
        loop {
            let fields = [(Arc::from("a"), value.clone()), (Arc::from("b"), value)];
            match Rich::entity("x".into()).with_fields(fields) {
                Ok(rich) => value = Value::rich(rich),
                Err(kind) => {
                    assert_eq!(kind, ErrorKind::Value);
                    break;
                }
            }
            levels += 1;
        }
        assert!((8..64).contains(&levels));
    }
}
