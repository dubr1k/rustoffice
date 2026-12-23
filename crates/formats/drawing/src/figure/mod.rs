//! Фигуры листа и документа. Имена элементов у них одинаковые, а пространства
//! имён разные, поэтому части фигуры ищутся по местным именам.

mod read;
mod text;
mod write;

pub use read::{Reader, piece};
pub(crate) use text::body;
pub use text::{body_properties_xml, change_body_properties, change_text, text_xml};
pub use write::{change_look, look_at_xml, look_xml};
