//! Диаграмма DrawingML: чтение, создание, правка и обновление сохранённых
//! точек.

mod appearance;
mod axes;
mod cache;
mod parts;
mod pivot;
mod plots;
mod points;
mod read;
mod series;
mod source;
mod write;

pub use appearance::apply_appearance;
pub use cache::{CachedReference, references, replace_points};
pub use pivot::{link_pivot, pivot_source};
pub use read::{is_editable, parse, read};
pub use source::{Sources, store};
pub use write::{create, link_book, update};
