//! Проект VBA в файлах Office (MS-OVBA) и его формы (MS-OFORMS).
//!
//! Читается и записывается только исходный текст. Скомпилированный код рядом
//! с ним пропускается, ничего из проекта не запускается.

mod compression;
mod dir;
mod form;
mod modules;
mod package;
mod place;
mod settings;
mod write;

#[cfg(test)]
mod tests;

pub use package::{kind_for, own_module, to_package};
pub use place::{from_bytes, from_package, from_storage};
pub use write::{to_bytes, to_storage, unwritable};

/// Папка с кодом внутри проекта.
const CODE: &str = "VBA";
