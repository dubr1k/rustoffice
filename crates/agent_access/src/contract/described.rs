//! JSON Schema по типам Rust.

use std::collections::BTreeMap;

use ro_i18n::Language;
use serde_json::{Map, Value, json};

/// Тип, который умеет описать себя схемой.
pub trait Described {
    fn schema(language: Language) -> Value;

    /// Поле с таким типом можно не передавать.
    const OPTIONAL: bool = false;
}

macro_rules! plain {
    ($($type:ty => $schema:tt),* $(,)?) => {$(
        impl Described for $type {
            fn schema(_: Language) -> Value {
                json!($schema)
            }
        }
    )*};
}

plain! {
    String => {"type": "string"},
    bool => {"type": "boolean"},
    usize => {"type": "integer", "minimum": 0},
    u32 => {"type": "integer", "minimum": 0},
    u64 => {"type": "integer", "minimum": 0},
    Value => {},
    Map<String, Value> => {"type": "object"},
}

impl<T: Described> Described for Option<T> {
    const OPTIONAL: bool = true;

    fn schema(language: Language) -> Value {
        T::schema(language)
    }
}

impl<T: Described> Described for Vec<T> {
    fn schema(language: Language) -> Value {
        json!({"type": "array", "items": T::schema(language)})
    }
}

impl<T: Described> Described for BTreeMap<String, T> {
    fn schema(language: Language) -> Value {
        json!({"type": "object", "additionalProperties": T::schema(language)})
    }
}

/// Правка описана в каталоге. Полные схемы выдаёт capabilities, чтобы не
/// загружать их в описание каждого инструмента.
impl Described for ro_commands::Edit {
    fn schema(language: Language) -> Value {
        json!({
            "type": "object",
            "properties": {"op": {"type": "string"}},
            "required": ["op"],
            "description": language.pick(
                "операции и их поля выдаёт capabilities с параметром kind",
                "capabilities with the kind parameter lists the operations and their fields",
            ),
        })
    }
}

impl Described for ro_commands::Item {
    fn schema(_: Language) -> Value {
        json!({
            "type": "object",
            "properties": {
                "at": {"type": "string"},
                "kind": {"type": "string"},
                "text": {"type": "string"},
            },
            "required": ["at", "kind"],
        })
    }
}

impl Described for ro_commands::Change {
    fn schema(_: Language) -> Value {
        json!({
            "type": "object",
            "properties": {
                "edit": {"type": "integer"},
                "at": {"type": "string"},
                "copy_at": {"type": "string"},
                "rect": {"type": "array", "items": {"type": "number"}},
                "before": {"type": "string"},
                "after": {"type": "string"},
                "doubts": {"type": "array", "items": {"type": "string"}},
            },
            "required": ["at", "before", "after"],
        })
    }
}

impl Described for ro_commands::Difference {
    fn schema(_: Language) -> Value {
        json!({
            "type": "object",
            "properties": {
                "at": {"type": "string"},
                "before": {"type": "string"},
                "after": {"type": "string"},
            },
            "required": ["at"],
        })
    }
}

/// Объявляет структуру вместе с описанием полей на двух языках. Структура и
/// схема не могут разойтись.
macro_rules! record {
    (
        $(#[$meta:meta])*
        pub struct $name:ident {
            $(
                $(#[$attribute:meta])*
                $field:ident: $type:ty = $russian:literal, $english:literal;
            )*
        }
    ) => {
        $(#[$meta])*
        pub struct $name {
            $($(#[$attribute])* pub $field: $type,)*
        }

        impl $crate::contract::Described for $name {
            fn schema(language: ro_i18n::Language) -> serde_json::Value {
                use $crate::contract::Described;
                let mut properties = serde_json::Map::new();
                let mut required: Vec<&str> = Vec::new();
                $(
                    let mut schema = <$type as Described>::schema(language);
                    let about: &str = language.pick($russian, $english);
                    if !about.is_empty() {
                        schema["description"] = about.into();
                    }
                    let name = stringify!($field).trim_start_matches("r#");
                    properties.insert(name.to_owned(), schema);
                    if !<$type as Described>::OPTIONAL {
                        required.push(name);
                    }
                )*
                serde_json::json!({
                    "type": "object",
                    "properties": properties,
                    "required": required,
                    "additionalProperties": false,
                })
            }
        }
    };
}

pub(crate) use record;
