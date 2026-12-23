//! Контуры фигур: пути SVG и готовые фигуры OpenDocument.

mod formula;
mod path;
mod read;
mod write;

pub(crate) use path::{custom, path, polygon};
pub(crate) use read::enhanced;
pub(crate) use write::written;
