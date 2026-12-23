//! Черновая копия документа, на которой проверяются правки.

use ro_session::{Model, Session, Transaction};

use crate::CommandError;

/// Операции применяются по очереди и собираются в один шаг отмены. Настоящий
/// документ меняется только после проверки всего списка.
pub(crate) struct Scratch<M: Model> {
    session: Session<M>,
    pub operations: Vec<M::Operation>,
    pub selection: Option<M::Selection>,
}

impl<M: Model> Scratch<M>
where
    M::Error: ro_i18n::Localize,
{
    pub fn new(model: M) -> Self {
        Self {
            session: Session::new(model),
            operations: Vec::new(),
            selection: None,
        }
    }

    pub fn model(&self) -> &M {
        self.session.model()
    }

    /// Сообщает черновику то, что не входит в правки: кто их делает.
    pub fn brief(&mut self, change: impl FnOnce(&mut M)) {
        self.session.brief(change);
    }

    pub fn commit(&mut self, transaction: Transaction<M>) -> Result<(), CommandError> {
        let model = self.session.model();
        // Документ получит операции одним списком, поэтому связанные правки
        // дополняются здесь, пока видно состояние перед каждой.
        let operations = model.complete(transaction.operations);
        let operations = operations.map_err(|error| CommandError::invalid(&error))?;
        let operations: Vec<_> = operations
            .into_iter()
            .map(|item| model.seal(item))
            .collect();
        let selection = transaction.selection.clone();
        self.session
            .commit(Transaction {
                label: transaction.label,
                operations: operations.clone(),
                selection: transaction.selection,
            })
            .map_err(|error| CommandError::invalid(&error))?;
        self.operations.extend(operations);
        self.selection = selection.or_else(|| self.selection.take());
        Ok(())
    }

    pub fn into_model(self) -> (M, Vec<M::Operation>, Option<M::Selection>) {
        let model = self.session.model().clone();
        (model, self.operations, self.selection)
    }
}
