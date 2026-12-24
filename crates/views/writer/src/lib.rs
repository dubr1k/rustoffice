//! Вид документа Writer: страницы, таблицы, каретка и ввод текста.
//!
//! Вид получает сеанс и меняет документ только операциями. Вёрстка хранится
//! между кадрами, после правки заново считаются изменённые абзацы.

mod columns;
mod cuts;
mod folio;
mod footnotes;
mod formula;
mod heads;
mod input;
mod justify;
mod layout;
mod marks;
mod objects;
mod pages;
mod paint;
mod paper;
mod preview;
mod review;
mod ruler;
mod shape;
mod table;
mod tabs;
mod thumbnail;
mod uneven;
mod view;
mod wrapping;

pub use formula::formula_sample;
pub use pages::{PageHeading, WriterPages};
pub use view::{WriterShown, WriterView};
