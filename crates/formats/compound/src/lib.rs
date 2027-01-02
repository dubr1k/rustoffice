//! Составной файл OLE (MS-CFB). В нём лежат DOC, XLS и PPT, зашифрованные
//! документы OOXML, проекты VBA и вложенные объекты.
//!
//! Файл читается в дерево целиком, правится в памяти и записывается заново.

mod properties;
mod read;
mod storage;
mod write;

pub use properties::{program, properties, set_properties};
pub use read::{is_compound, open};
pub use storage::{Class, Node, Storage};
pub use write::write;
