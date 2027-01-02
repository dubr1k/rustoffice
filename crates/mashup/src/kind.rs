//! Типы M. Вместе с основой хранится уточнение: `Int64.Type` остаётся числом,
//! но преобразование и запись в книгу их различают.

use std::fmt;
use std::sync::Arc;

use crate::value::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Base {
    Any,
    AnyNonNull,
    None,
    Null,
    Logical,
    Number,
    /// Целое: `Int64.Type`, `Int32.Type` и подобные.
    Integer,
    Currency,
    Percentage,
    Text,
    Date,
    Time,
    DateTime,
    DateTimeZone,
    Duration,
    Binary,
    List,
    Record,
    Table,
    Function,
    Type,
}

/// Имена и типы полей записи или столбцов.
pub type Parts = Arc<[(Arc<str>, Kind)]>;

/// Ключ таблицы в её типе.
#[derive(Debug, Clone, PartialEq)]
pub struct Key {
    pub columns: Vec<Arc<str>>,
    pub is_primary: bool,
}

/// Редкие подробности: необязательные поля, итог функции, ключи таблицы.
#[derive(Debug, Clone, Default)]
pub struct Detail {
    /// Номера необязательных полей записи или аргументов функции.
    pub optional: Vec<usize>,
    /// Запись допускает и другие поля.
    pub is_open: bool,
    /// Что возвращает функция.
    pub result: Option<Kind>,
    pub keys: Vec<Key>,
    pub partition: Option<Vec<Arc<str>>>,
    /// Уточнения для источника данных. Типы они не различают.
    pub facets: Vec<(&'static str, Value)>,
}

impl PartialEq for Detail {
    fn eq(&self, other: &Self) -> bool {
        self.optional == other.optional
            && self.is_open == other.is_open
            && self.result == other.result
            && self.keys == other.keys
            && self.partition == other.partition
    }
}

#[derive(Clone)]
pub struct Kind {
    pub base: Base,
    pub is_nullable: bool,
    /// Поля записи или столбцы таблицы, для списка — одно поле без имени.
    pub parts: Option<Parts>,
    /// Читается через `detail()`: чаще всего подробностей нет.
    pub(crate) detail: Option<Arc<Detail>>,
}

impl PartialEq for Kind {
    fn eq(&self, other: &Self) -> bool {
        self.base == other.base
            && self.is_nullable == other.is_nullable
            && self.parts == other.parts
            && (self.detail == other.detail || self.detail() == other.detail())
    }
}

impl Kind {
    pub const fn new(base: Base) -> Self {
        Self {
            base,
            is_nullable: matches!(base, Base::Any | Base::Null),
            parts: None,
            detail: None,
        }
    }

    pub fn detail(&self) -> Detail {
        self.detail.as_deref().cloned().unwrap_or_default()
    }

    #[must_use]
    pub fn detailed(mut self, change: impl FnOnce(&mut Detail)) -> Self {
        let mut own = self.detail();
        change(&mut own);
        self.detail = Some(Arc::new(own));
        self
    }

    pub const ANY: Self = Self::new(Base::Any);

    #[must_use]
    pub fn nullable(mut self) -> Self {
        self.is_nullable = true;
        if self.base == Base::AnyNonNull {
            self.base = Base::Any;
        }
        self
    }

    pub fn named(name: &str) -> Option<Self> {
        Some(Self::new(match name {
            "any" => Base::Any,
            "anynonnull" => Base::AnyNonNull,
            "none" => Base::None,
            "null" => Base::Null,
            "logical" => Base::Logical,
            "number" => Base::Number,
            "text" => Base::Text,
            "date" => Base::Date,
            "time" => Base::Time,
            "datetime" => Base::DateTime,
            "datetimezone" => Base::DateTimeZone,
            "duration" => Base::Duration,
            "binary" => Base::Binary,
            "list" => Base::List,
            "record" => Base::Record,
            "table" => Base::Table,
            "function" | "action" => Base::Function,
            "type" => Base::Type,
            _ => return None,
        }))
    }

    pub fn name(&self) -> &'static str {
        match self.base {
            Base::Any => "any",
            Base::AnyNonNull => "anynonnull",
            Base::None => "none",
            Base::Null => "null",
            Base::Logical => "logical",
            Base::Number | Base::Integer | Base::Currency | Base::Percentage => "number",
            Base::Text => "text",
            Base::Date => "date",
            Base::Time => "time",
            Base::DateTime => "datetime",
            Base::DateTimeZone => "datetimezone",
            Base::Duration => "duration",
            Base::Binary => "binary",
            Base::List => "list",
            Base::Record => "record",
            Base::Table => "table",
            Base::Function => "function",
            Base::Type => "type",
        }
    }

    /// Имя с уточнением, как в `Table.Schema`.
    pub fn full_name(&self) -> &'static str {
        match self.base {
            Base::Any => "Any.Type",
            Base::AnyNonNull => "AnyNonNull.Type",
            Base::None => "None.Type",
            Base::Null => "Null.Type",
            Base::Logical => "Logical.Type",
            Base::Number => "Number.Type",
            Base::Integer => "Int64.Type",
            Base::Currency => "Currency.Type",
            Base::Percentage => "Percentage.Type",
            Base::Text => "Text.Type",
            Base::Date => "Date.Type",
            Base::Time => "Time.Type",
            Base::DateTime => "DateTime.Type",
            Base::DateTimeZone => "DateTimeZone.Type",
            Base::Duration => "Duration.Type",
            Base::Binary => "Binary.Type",
            Base::List => "List.Type",
            Base::Record => "Record.Type",
            Base::Table => "Table.Type",
            Base::Function => "Function.Type",
            Base::Type => "Type.Type",
        }
    }

    pub fn accepts(&self, value: &Value) -> bool {
        if matches!(value, Value::Null) {
            return self.is_nullable;
        }
        match self.base {
            Base::Any | Base::AnyNonNull => true,
            Base::None | Base::Null => false,
            _ => self.name() == value.type_name(),
        }
    }
}

impl fmt::Debug for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_nullable && !matches!(self.base, Base::Any | Base::Null) {
            f.write_str("nullable ")?;
        }
        f.write_str(self.full_name())
    }
}
