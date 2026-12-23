//! Работа с файлами пользователя.
//!
//! Новая запись сначала попадает во временный файл рядом с целью, сбрасывается
//! на диск и перечитывается. Цель появляется или меняется одним действием.

mod beside;
mod drafts;
mod error;
mod fingerprint;
mod notes;
mod temporary;
mod versions;
mod write;

pub use beside::{locate_beside, read_beside};
pub use drafts::{Draft, Drafts};
pub use error::StorageError;
pub use fingerprint::Fingerprint;
pub use notes::find_note;
pub use versions::{Version, Versions};
pub use write::{Stored, read, replace, replace_from, write_copy, write_new};
