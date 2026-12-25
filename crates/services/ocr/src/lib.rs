//! Локальное распознавание текста.
//!
//! Tesseract запускается отдельным процессом и получает только выбранную
//! область. Изображение и ответ идут через каналы, временных файлов нет.
//! Без Tesseract остальные возможности работают как обычно.

mod auto;
mod dictionaries;
mod engine;
mod error;
mod reader;
mod region;
mod table;

pub use auto::AUTO_LANGUAGES;
pub use engine::{Engine, Scan};
pub use error::OcrError;
pub use reader::Reader;
pub use region::{DEFAULT_LANGUAGES, recognize_region};
pub use table::Word;
