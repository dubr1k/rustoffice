//! Модель данных, к которой обращаются функции CUBE.
//!
//! Движок формул не знает, как она устроена. Вызывающая программа передаёт
//! готовый снимок через [`Book::set_cube`](crate::Book::set_cube). Без него
//! функции оставляют сохранённое значение, как и другие внешние функции.

use std::sync::Arc;

use crate::value::{ErrorKind, Value};

/// Член модели. Ячейка показывает подпись, а другие функции CUBE видят адрес.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CubeMember {
    /// Полный адрес MDX.
    pub name: Arc<str>,
    pub caption: Arc<str>,
}

/// Аргумент функции CUBE: адрес текстом или члены, найденные другой функцией.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CubeArgument {
    Text(Arc<str>),
    Members(Arc<[CubeMember]>),
}

/// Порядок членов набора: аргумент `sort_order` функции CUBESET.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CubeOrder {
    Kept,
    ByValue {
        is_descending: bool,
    },
    ByCaption {
        is_descending: bool,
    },
    /// По самим значениям: числа и даты по возрастанию, затем текст.
    Natural {
        is_descending: bool,
    },
}

pub trait Cube: std::fmt::Debug + Send + Sync {
    /// Один член. Несколько адресов складываются в сочетание.
    fn member(&self, parts: &[CubeArgument]) -> Result<CubeMember, ErrorKind>;

    fn set(
        &self,
        parts: &[CubeArgument],
        order: CubeOrder,
        by: Option<&CubeArgument>,
    ) -> Result<Arc<[CubeMember]>, ErrorKind>;

    /// Значение меры. Пустое значение — `Value::Blank`.
    fn value(&self, parts: &[CubeArgument]) -> Result<Value, ErrorKind>;

    /// Часть показателя KPI: 1 — значение, 2 — цель, 3 — статус, 4 — тренд,
    /// 5 — вес, 6 — текущий период.
    fn kpi(&self, name: &str, part: i64) -> Result<CubeMember, ErrorKind>;

    fn property(&self, member: &CubeArgument, name: &str) -> Result<Value, ErrorKind>;
}
