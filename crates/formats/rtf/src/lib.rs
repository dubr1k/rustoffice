//! RTF в общее описание текстового документа и обратно.
//!
//! Файл чужой: вложенные объекты, сценарии и ссылки на другие файлы не
//! открываются, поля с запуском программ остаются текстом.

mod error;
mod read;
mod token;
mod write;

pub use error::RtfError;
pub use read::read;
pub use write::write;

/// Похоже ли начало файла на RTF.
pub fn is_rtf(bytes: &[u8]) -> bool {
    bytes
        .strip_prefix(b"\xEF\xBB\xBF")
        .unwrap_or(bytes)
        .starts_with(b"{\\rtf")
}
