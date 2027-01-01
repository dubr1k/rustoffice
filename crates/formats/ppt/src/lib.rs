//! Презентации PowerPoint 97–2003 (MS-PPT) в модель слайдов
//! [`ro_slides::Presentation`] и обратно.
//!
//! Файл — составной контейнер OLE. Поток `PowerPoint Document` хранит объекты
//! всех сохранений подряд, а перечень в конце говорит, где последние. Макросы,
//! связи и внедрённые программы при чтении не запускаются.

mod error;
mod file;
mod ids;
mod lost;
mod pictures;
mod read;
mod write;

pub use error::PptError;
pub use read::{Reading, is_ppt, read, read_at};
pub use write::write;

/// Предел сетки, восстанавливаемой по прямоугольникам. Группа с немногими
/// фигурами может описывать огромную разреженную таблицу.
const MAX_TABLE_CELLS: usize = 8192;
