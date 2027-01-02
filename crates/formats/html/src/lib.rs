//! HTML в нейтральный фрагмент документа и обратно, страница целиком — в
//! текстовый документ и обратно.
//!
//! Разметка чужая: сценарии, стили внешних файлов и адреса рисунков не
//! открываются. Берутся только текст, оформление и рисунки, записанные прямо
//! в странице.

mod page;
mod read;
mod write;

pub use page::{
    PageError, PageNode, PageRow, PageTable, page, page_tables, read_page, select_rows,
};
pub use read::{MAX_BYTES, read};
pub use write::write;
