//! Презентации OpenDocument.
//!
//! Чтение даёт модель редактора слайдов: каждая страница-образец становится
//! макетом, оформление записывается прямо у фигур. Запись идёт обратно тем же
//! путём и проверяется повторным чтением.

mod geometry;
mod read;
mod recording;
mod symbol;
mod transition;
mod units;
mod write;

pub use read::read;
pub use write::write;
