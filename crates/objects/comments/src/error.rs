use ro_i18n::{Language, Localize, localized_error, tr};

use crate::CommentId;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommentError {
    /// Текст пуст.
    Empty,
    Unknown(CommentId),
}

impl Localize for CommentError {
    fn localize(&self, language: Language) -> String {
        match self {
            Self::Empty => tr!(
                language,
                "введите текст примечания",
                "enter the comment text"
            ),
            Self::Unknown(id) => tr!(language, "нет примечания {id}", "no comment {id}"),
        }
    }
}

localized_error!(CommentError);
