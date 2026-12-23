//! Вставка из нескольких правок. Документ меняется, только когда удались все,
//! и отменяются они вместе.

use ro_session::{MergeKey, Model, Session, Transaction};

use crate::LABEL;

pub(crate) struct Steps<M: Model> {
    trial: Session<M>,
    key: MergeKey,
}

impl<M: Model> Steps<M> {
    pub fn new(session: &Session<M>) -> Self {
        Self {
            trial: session.clone(),
            // У каждой вставки свой ключ: две подряд отменяются порознь.
            key: MergeKey(u64::MAX / 4 + session.revision().value()),
        }
    }

    pub fn model(&self) -> &M {
        self.trial.model()
    }

    pub fn selection(&self) -> &M::Selection {
        self.trial.selection()
    }

    pub fn select(&mut self, selection: M::Selection) {
        self.trial.select(selection);
    }

    pub fn run(&mut self, edit: Transaction<M>) -> Result<(), M::Error> {
        let edit = Transaction {
            label: LABEL,
            ..edit
        };
        self.trial.commit_merging(edit, self.key)
    }

    pub fn apply(&mut self, operations: Vec<M::Operation>) -> Result<(), M::Error> {
        self.run(Transaction::new(LABEL, operations))
    }

    pub fn finish(self, session: &mut Session<M>) {
        *session = self.trial;
    }
}
