//! Модель Power Pivot из книги Excel: часть `xl/model/item.data`.
//!
//! Внутри лежит резервная копия базы Analysis Services (MS-XLDM): каталог
//! файлов, описания в XML и столбцы, сжатые словарём, повторами и упаковкой в
//! биты. Здесь читаются таблицы, связи, меры, вычисляемые столбцы и KPI.
//! Записи нет. Порядок разбора сверен с открытым проектом pbixray (MIT).

mod archive;
mod column;
mod dictionary;
mod model;
mod xpress;

use std::fmt;

pub use column::{Kind, Value};
pub use model::{Column, Kpi, Measure, PowerPivot, Relation, Table};

/// Почему модель не прочиталась.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fault {
    /// Это не резервная копия модели или она повреждена.
    Broken(&'static str),
    /// Модель зашифрована либо сжата способом, который Excel не пишет.
    Unsupported(&'static str),
    TooLarge,
    /// Таблицы или столбца с таким именем нет.
    Unknown(String),
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Broken(place) => write!(f, "the data model is damaged: {place}"),
            Self::Unsupported(what) => write!(f, "the data model is not supported: {what}"),
            Self::TooLarge => f.write_str("the data model is too large"),
            Self::Unknown(name) => write!(f, "the data model has no {name}"),
        }
    }
}

impl std::error::Error for Fault {}
