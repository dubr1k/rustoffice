//! Исходный код на экране: номера строк, раскраска, набор с отступами и переход
//! к строке.
//!
//! Какой это язык, вид не знает: участки текста с их смыслом и начало блоков
//! сообщает владелец.

mod blocks;
mod paint;
mod prose;
mod typing;
mod view;

pub use paint::{Span, Tone};
pub use view::{CodeView, Grammar, Marks, Shown};
