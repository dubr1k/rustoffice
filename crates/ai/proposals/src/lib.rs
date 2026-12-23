//! Предложения модели ИИ.
//!
//! Ответ модели — недоверенные данные. Пакет разбирает его, пропускает только
//! разрешённые операции внутри выделения, проверяет их на копии документа и
//! применяет выбранное пользователем одним шагом отмены.

mod citation;
mod contract;
mod difference;
mod proposal;
mod reply;

pub use citation::{Answer, Mention};
pub use contract::{prompt, repair};
pub use difference::{Piece, PieceKind, compare_words};
pub use proposal::{Proposal, ProposalError, Suggestion};
