//! Общие средства чтения недоверенных файлов.
//!
//! Главная идея записи — не пересобирать XML, а вырезать и заменять точные
//! диапазоны исходных байтов. Всё, чего правка не коснулась, остаётся прежним.

pub mod base64;
pub mod bytes;
pub mod charset;
mod error;
mod limits;
pub mod measure;
mod moment;
mod patch;
pub mod raster;
pub mod xml;

pub use error::CodecError;
pub use limits::Limits;
pub use moment::Moment;
pub use patch::{Patch, PatchError};
