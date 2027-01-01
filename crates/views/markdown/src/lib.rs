//! Вид Markdown: исходник без изменений, визуальная правка и предпросмотр. Предпросмотр
//! ничего не исполняет и не обращается к сети, рисунки берёт только из папки
//! документа.
//!
//! [`SourceView`] — тот же редактор строк для другого языка: им пользуется вид
//! LaTeX.

mod code;
mod copying;
mod editor;
mod figure;
mod gesture;
mod grammar;
mod highlight;
mod keys;
mod lines;
mod lists;
mod pages;
mod passage;
mod preview;
mod row;
mod stack;
mod table;
mod tree;
mod view;
mod visual;

pub use figure::{PictureFolder, ReadPicture};
pub use grammar::{Grammar, Ink, SourceShown, SourceView};
pub use pages::{MarkdownPages, MarkdownTape};
pub use tree::read_only;
pub use view::{MarkdownShown, MarkdownView, Mode};
