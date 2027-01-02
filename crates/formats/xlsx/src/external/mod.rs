//! Другие книги, подключения, запросы и модель данных. Чужие файлы и адреса
//! при чтении и записи не открываются.

pub(crate) mod analysis;
pub(crate) mod books;
pub(crate) mod links;
pub(crate) mod mashup;
mod pivot_data;
mod sources;
pub(crate) mod update;

pub(crate) use sources::read as sources;
