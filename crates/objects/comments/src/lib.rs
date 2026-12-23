//! Обсуждения документа. Место обсуждения знает редактор: у слайда это фигура,
//! у текста — выделенный фрагмент. Здесь только высказывания и их правка.

mod edit;
mod error;
mod thread;

pub use edit::{ThreadEdit, edit};
pub use error::CommentError;
pub use thread::{CommentId, Remark, Signature, Thread, free_id};
