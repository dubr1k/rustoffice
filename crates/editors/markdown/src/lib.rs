//! Редактор Markdown.
//!
//! Источник истины — текст файла. Предпросмотр строится из него и знает
//! диапазоны исходника, но никогда не используется для записи.

mod commands;
mod link;
mod picture;
mod preview;
mod prose;
mod remarks;
mod table;

pub use commands::{headings, set_heading, set_task, tasks};
pub use link::{NoteFile, NoteLink, anchors, note_link, place_of};
pub use picture::local_picture;
pub use preview::{Block, BlockKind, CellAlignment, Inline, InlineStyle, preview};
pub use prose::{is_split, prose};
pub use remarks::remarks;
pub use ro_source::{
    CodeLanguage, EditError, LineEnding, Operation, Selection, Source,
    SourceSession as MarkdownSession, SourceTransaction as MarkdownTransaction, Syntax, code,
};

pub use table::{GfmEdit, GfmTable, insert_table};
