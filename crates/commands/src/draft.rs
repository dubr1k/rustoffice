//! Черновик документа для работы из многих шагов: каждая правка видна следующей,
//! а сам документ получает их все одним шагом отмены.

use ro_documents::OpenDocument;
use ro_i18n::{Language, Localize, Phrase};
use ro_session::{DocumentId, Model, Revision, Transaction};

use crate::plan::{Plan, Prepared};
use crate::scratch::Scratch;
use crate::surface::Surface;
use crate::{Change, CommandError, Edit, ErrorCode};

pub struct Draft<M: Model> {
    scratch: Scratch<M>,
    document: DocumentId,
    revision: Revision,
    /// Выделение, с которым начали.
    start: M::Selection,
    language: Language,
}

/// Черновик документа любого вида, в котором есть макросы.
pub enum AnyDraft {
    Writer(Box<Draft<ro_writer::Document>>),
    Sheets(Box<Draft<ro_sheets::Workbook>>),
    Slides(Box<Draft<ro_slides::Presentation>>),
}

impl<M: Model> Draft<M>
where
    M::Error: Localize,
{
    fn new(model: M, start: M::Selection, document: &OpenDocument, language: Language) -> Self {
        Self {
            start,
            scratch: Scratch::new(model),
            document: document.id(),
            revision: document.revision(),
            language,
        }
    }

    pub fn model(&self) -> &M {
        self.scratch.model()
    }

    /// Сообщает копии то, что не входит в правки: время пересчёта.
    pub fn brief(&mut self, change: impl FnOnce(&mut M)) {
        self.scratch.brief(change);
    }

    /// Готовая правка редактора, для которой нет адресной операции.
    pub fn commit(&mut self, transaction: Transaction<M>) -> Result<(), CommandError> {
        self.scratch.commit(transaction)
    }

    pub fn selection(&self) -> &M::Selection {
        self.scratch.selection.as_ref().unwrap_or(&self.start)
    }

    /// Выделение, которое получит документ вместе с правками.
    pub fn select(&mut self, selection: M::Selection) {
        self.scratch.selection = Some(selection);
    }

    /// Всё, что получит документ, по порядку.
    pub fn operations(&self) -> &[M::Operation] {
        &self.scratch.operations
    }

    pub fn is_changed(&self) -> bool {
        !self.scratch.operations.is_empty()
    }

    fn prepared(self, label: Phrase) -> (Transaction<M>, DocumentId, Revision) {
        let (_, operations, selection) = self.scratch.into_model();
        let mut transaction = Transaction::new(label, operations);
        transaction.selection = selection;
        (transaction, self.document, self.revision)
    }
}

macro_rules! draft {
    ($model:ty, $variant:ident) => {
        impl Draft<$model> {
            /// Та же операция, что у CLI, MCP и предложений ИИ.
            pub fn edit(&mut self, edit: &Edit) -> Result<Vec<Change>, CommandError> {
                crate::details::edit(&mut self.scratch, edit)
                    .unwrap_or_else(|| <$model>::edit(&mut self.scratch, edit, self.language))
            }

            /// Все правки одним шагом отмены.
            pub fn into_plan(self, label: Phrase) -> Plan {
                let (transaction, document, revision) = self.prepared(label);
                Plan::ready(document, revision, Prepared::$variant(transaction))
            }
        }
    };
}

draft!(ro_writer::Document, Writer);
draft!(ro_sheets::Workbook, Sheets);
draft!(ro_slides::Presentation, Slides);

/// Копия документа для правки. Сам документ не меняется.
pub fn draft(document: &OpenDocument, language: Language) -> Result<AnyDraft, CommandError> {
    if let Some(reason) = document.read_only() {
        return Err(CommandError::new(ErrorCode::Unsupported, &reason));
    }
    Ok(match document {
        OpenDocument::Writer(opened) => {
            let model = opened.session.model().whole().into_owned();
            let start = *opened.session.selection();
            AnyDraft::Writer(Box::new(Draft::new(model, start, document, language)))
        }
        OpenDocument::Sheets(opened) => {
            let model = opened.session.model().clone();
            let start = *opened.session.selection();
            AnyDraft::Sheets(Box::new(Draft::new(model, start, document, language)))
        }
        OpenDocument::Slides(opened) => {
            let model = opened.session.model().clone();
            let start = opened.session.selection().clone();
            AnyDraft::Slides(Box::new(Draft::new(model, start, document, language)))
        }
        OpenDocument::Markdown(_) | OpenDocument::Latex(_) | OpenDocument::Pdf(_) => {
            return Err(CommandError::new(
                ErrorCode::Unsupported,
                &Phrase::new(
                    "в документах этого вида нет макросов",
                    "documents of this kind have no macros",
                ),
            ));
        }
    })
}
