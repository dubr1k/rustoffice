//! Сравнение и объединение двух документов Writer. Итог — новый документ с
//! исправлениями на основе файла первого.

use ro_i18n::Phrase;
use ro_session::Session;
use ro_writer::{Compared, Document, Losses, Signature};

use crate::{DocumentError, OpenDocument, Opened};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Joining {
    /// Показать отличия второго документа от первого.
    Compare,
    /// Добавить исправления второго рецензента к исправлениям первого.
    Combine,
}

impl Joining {
    pub const ALL: [Self; 2] = [Self::Compare, Self::Combine];

    pub fn id(self) -> &'static str {
        match self {
            Self::Compare => "compare",
            Self::Combine => "combine",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.id() == id)
    }
}

impl OpenDocument {
    /// Собирает документ с исправлениями. Сами документы не меняются. Подпись
    /// и время получают исправления сравнения.
    pub fn joined(
        &self,
        other: &Self,
        kind: Joining,
        author: &str,
        created: String,
    ) -> Result<(Self, Losses), DocumentError> {
        let (Self::Writer(own), Self::Writer(theirs)) = (self, other) else {
            return Err(DocumentError::Unsupported(Phrase::new(
                "сравнение с исправлениями для документов этого вида",
                "comparison with tracked changes for documents of this kind",
            )));
        };
        if own.session.model().protection.is_some() {
            return Err(DocumentError::Unsupported(Phrase::new(
                "сравнение, пока правка первого документа ограничена",
                "comparison while editing of the first document is restricted",
            )));
        }
        let own_file = |name: &str| own.file.resource(name).map(<[u8]>::to_vec);
        let their_file = |name: &str| theirs.file.resource(name).map(<[u8]>::to_vec);
        let first = Compared {
            document: own.session.model(),
            resource: &own_file,
        };
        let second = Compared {
            document: theirs.session.model(),
            resource: &their_file,
        };
        let done = match kind {
            Joining::Compare => Document::compare(first, second, &Signature::new(author, created)),
            Joining::Combine => Document::combine(first, second),
        };
        let (base, done) = done.map_err(|error| DocumentError::of(&error))?;
        let mut session = Session::new(base);
        if !done.edit.operations.is_empty() {
            let applied = session.commit(done.edit);
            applied.map_err(|error| DocumentError::of(&error))?;
        }
        let mut joined = Self::Writer(Box::new(Opened {
            file: own.file.clone(),
            session,
            origin: own.origin.clone(),
            password: own.password.clone(),
            viewing: None,
        }));
        joined.mark_unsaved();
        Ok((joined, done.losses))
    }
}
