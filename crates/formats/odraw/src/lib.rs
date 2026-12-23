//! Рисунки двоичных файлов Office (OfficeArt): дерево фигур, их свойства и
//! хранилище картинок. Одинаковы в DOC, XLS и PPT.
//!
//! Пакет не знает, чем фигура привязана к документу: место, текст и связь с
//! объектом остаются в исходных байтах, их разбирает формат-владелец.
//! Запись устроена так же: [`write`] собирает фигуры и картинки, а место и
//! текст дописывает владелец.

mod figure;
mod hyperlink;
mod look;
mod path;
mod preset;
mod properties;
mod record;
mod shape;
mod store;
pub mod write;

pub use hyperlink::Hyperlink;
pub use look::{Paint, line_color};
pub use preset::{geometry, preset_of};
pub use properties::{Properties, id};
pub use record::{Record, Records};
pub use shape::{ANCHOR, Bounds, CHILD_ANCHOR, DATA, Shape, TEXT, shapes};
pub use store::{Blip, Store};
