//! Текст, таблицы и рисунки документа.

mod copy;
mod lists;
mod paste;
mod table;

pub(crate) use copy::copy;
pub(crate) use paste::paste;
