//! Примечания DOCX. Тексты лежат в `comments.xml`, связи ответов и отметки о
//! решении — в `commentsExtended.xml`, время по UTC — в
//! `commentsExtensible.xml`, а границы обсуждаемого текста — в самом документе.

pub(crate) mod marks;
pub(crate) mod parts;
pub(crate) mod ranges;
mod read;
mod time;
pub(crate) mod write;

pub(crate) use read::{Discussion, read};

pub(crate) const WORD_2010: &str = "http://schemas.microsoft.com/office/word/2010/wordml";
pub(crate) const COMPATIBILITY: &str =
    "http://schemas.openxmlformats.org/markup-compatibility/2006";
