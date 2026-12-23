//! Восстановление документа после сбоя в чужой правке.

use super::{Concurrent, JointError, Sight};
use crate::Session;

impl<M: Concurrent> Session<M> {
    /// Собирает документ заново из целой копии и записей, которые появились
    /// после неё. Правка, на которой программа сбилась, в записи не попала.
    /// Шаги отмены остаются только из копии.
    pub fn recover(&mut self, spare: Self) -> Result<(), JointError> {
        let mut next = spare;
        let seen = next.seen();
        let missed = self.records_after(seen).ok_or(JointError::Forgotten)?;
        let missed = missed.to_vec();
        next.join(self.lane(), seen);
        for record in missed {
            next.receive(&record)?;
        }
        next.joint = self.joint.take();
        next.journal = std::mem::take(&mut self.journal);
        self.restore(next);
        Ok(())
    }

    /// Ставит на место документа его целую копию.
    pub fn restore(&mut self, mut spare: Self) {
        // Прежние номера ревизий уже показывали другое содержимое.
        spare.revision = self.revision;
        spare.revision.bump();
        spare.sight = Sight::default();
        *self = spare;
    }
}
