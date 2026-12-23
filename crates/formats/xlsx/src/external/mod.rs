//! Другие книги, подключения, запросы и модель данных. Чужие файлы и адреса
//! при чтении и записи не открываются.

pub(crate) mod books;
mod mashup;
mod sources;
pub(crate) mod update;

pub(crate) use sources::read as sources;
