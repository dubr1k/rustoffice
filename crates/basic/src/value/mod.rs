//! Значения языка.

mod arithmetic;
mod array;
mod collection;
mod compare;
mod convert;
pub(crate) mod date;
mod like;
pub(crate) mod meter;
mod object;
mod pattern;
mod text;

use std::rc::Rc;

pub(crate) use arithmetic::{Rules, binary, negate, not};
pub use array::Array;
pub use collection::{Collection, Dictionary};
pub(crate) use compare::Order;
pub(crate) use date::parse as parse_date;
pub use object::{Foreign, Object};
pub(crate) use object::{Instance, Record, Slot, farewells, slot};
pub use pattern::Pattern;
pub use text::Text;

use crate::syntax::Name;

/// Денежное значение хранится целым числом десятитысячных.
pub(crate) const CENTS: i64 = 10_000;

#[derive(Debug, Clone, Default)]
pub enum Value {
    #[default]
    Empty,
    Null,
    /// Пропущенный необязательный аргумент.
    Missing,
    Boolean(bool),
    Byte(u8),
    Integer(i16),
    Long(i32),
    Huge(i64),
    Single(f32),
    Double(f64),
    Currency(i64),
    Date(f64),
    Text(Text),
    /// `CVErr` и ошибки ячеек.
    Error(i32),
    Object(Object),
    Array(Rc<Array>),
    Record(Rc<Record>),
}

impl Value {
    pub fn text(text: impl Into<Box<str>>) -> Self {
        Self::Text(Text::from(text))
    }

    pub fn object(own: impl Foreign) -> Self {
        Self::Object(Object::Foreign(Rc::new(own)))
    }

    pub const NOTHING: Self = Self::Object(Object::Nothing);

    /// Целое в самом узком подходящем типе, не уже `Integer`.
    pub fn whole_number(value: i64) -> Self {
        if let Ok(own) = i16::try_from(value) {
            return Self::Integer(own);
        }
        i32::try_from(value).map_or(Self::Huge(value), Self::Long)
    }

    /// Счётчик: в Office это всегда `Long`.
    pub fn count(value: usize) -> Self {
        i32::try_from(value).map_or(Self::Huge(value as i64), Self::Long)
    }

    /// Объект хозяина нужного вида.
    pub fn foreign<T: Foreign>(&self) -> Option<&T> {
        match self {
            Self::Object(Object::Foreign(own)) => {
                let own: &dyn std::any::Any = &**own;
                own.downcast_ref()
            }
            _ => None,
        }
    }

    /// Имя типа для `TypeName`.
    pub fn type_name(&self) -> String {
        match self {
            Self::Empty => "Empty",
            Self::Null => "Null",
            Self::Missing | Self::Error(_) => "Error",
            Self::Boolean(_) => "Boolean",
            Self::Byte(_) => "Byte",
            Self::Integer(_) => "Integer",
            Self::Long(_) => "Long",
            Self::Huge(_) => "LongLong",
            Self::Single(_) => "Single",
            Self::Double(_) => "Double",
            Self::Currency(_) => "Currency",
            Self::Date(_) => "Date",
            Self::Text(_) => "String",
            Self::Object(own) => own.class(),
            Self::Array(own) => return format!("{}()", own.kind.title()),
            Self::Record(own) => &own.name,
        }
        .to_owned()
    }

    /// Число для `VarType`.
    pub(crate) fn type_number(&self) -> i32 {
        match self {
            Self::Empty => 0,
            Self::Null => 1,
            Self::Integer(_) => 2,
            Self::Long(_) => 3,
            Self::Single(_) => 4,
            Self::Double(_) => 5,
            Self::Currency(_) => 6,
            Self::Date(_) => 7,
            Self::Text(_) => 8,
            Self::Object(_) => 9,
            Self::Missing | Self::Error(_) => 10,
            Self::Boolean(_) => 11,
            Self::Byte(_) => 17,
            Self::Huge(_) => 20,
            Self::Record(_) => 36,
            Self::Array(own) => 8192 + own.kind.number(),
        }
    }
}

/// Объявленный тип переменной.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    Variant,
    Boolean,
    Byte,
    Integer,
    Long,
    Huge,
    Single,
    Double,
    Currency,
    Date,
    Text,
    /// Строка постоянной длины.
    Fixed(u32),
    /// Объект любого класса.
    Object,
    /// Объект класса проекта. Чужие классы проверяет хозяин.
    Class(Name),
    /// `As New`: объект создаётся при первом обращении.
    New(Name),
    Record(Name),
    Array(Box<Kind>),
}

impl Kind {
    /// Встроенный тип по имени.
    pub(crate) fn of(name: &str) -> Option<Self> {
        Some(match name {
            "variant" | "any" => Self::Variant,
            "boolean" => Self::Boolean,
            "byte" => Self::Byte,
            "integer" => Self::Integer,
            "long" => Self::Long,
            "longlong" | "longptr" => Self::Huge,
            "single" => Self::Single,
            "double" | "decimal" => Self::Double,
            "currency" => Self::Currency,
            "date" => Self::Date,
            "string" => Self::Text,
            "object" => Self::Object,
            _ => return None,
        })
    }

    fn title(&self) -> &str {
        match self {
            Self::Variant => "Variant",
            Self::Boolean => "Boolean",
            Self::Byte => "Byte",
            Self::Integer => "Integer",
            Self::Long => "Long",
            Self::Huge => "LongLong",
            Self::Single => "Single",
            Self::Double => "Double",
            Self::Currency => "Currency",
            Self::Date => "Date",
            Self::Text | Self::Fixed(_) => "String",
            Self::Object => "Object",
            Self::Class(name) | Self::New(name) | Self::Record(name) => name,
            Self::Array(own) => own.title(),
        }
    }

    fn number(&self) -> i32 {
        match self {
            Self::Variant | Self::Array(_) => 12,
            Self::Boolean => 11,
            Self::Byte => 17,
            Self::Integer => 2,
            Self::Long => 3,
            Self::Huge => 20,
            Self::Single => 4,
            Self::Double => 5,
            Self::Currency => 6,
            Self::Date => 7,
            Self::Text | Self::Fixed(_) => 8,
            Self::Object | Self::Class(_) | Self::New(_) => 9,
            Self::Record(_) => 36,
        }
    }

    pub(crate) fn is_object(&self) -> bool {
        matches!(self, Self::Object | Self::Class(_) | Self::New(_))
    }

    /// Начальное значение. Запись собирает исполнитель: он знает её поля.
    pub(crate) fn blank(&self) -> Value {
        match self {
            Self::Variant | Self::Record(_) => Value::Empty,
            Self::Boolean => Value::Boolean(false),
            Self::Byte => Value::Byte(0),
            Self::Integer => Value::Integer(0),
            Self::Long => Value::Long(0),
            Self::Huge => Value::Huge(0),
            Self::Single => Value::Single(0.0),
            Self::Double => Value::Double(0.0),
            Self::Currency => Value::Currency(0),
            Self::Date => Value::Date(0.0),
            Self::Text => Value::from(""),
            Self::Fixed(size) => Value::text("\0".repeat(*size as usize)),
            Self::Object | Self::Class(_) | Self::New(_) => Value::NOTHING,
            Self::Array(own) => Value::Array(Rc::new(Array::empty((**own).clone()))),
        }
    }
}
