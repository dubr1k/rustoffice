//! Воспроизведение шагов истории: по нему действия записываются в макрос.

use ro_i18n::Phrase;

use super::Session;
use crate::{DocumentId, Model};

/// Место в истории, с которого началась запись.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mark<M: Model> {
    document: DocumentId,
    /// Первый шаг записи не раньше этой метки.
    state: u64,
    pub selection: M::Selection,
}

/// Шаги, сделанные после метки, вместе с документом, к которому их применяли.
#[derive(Debug, Clone)]
pub struct Tape<M: Model>(Session<M>);

/// Один шаг: документ до него и после.
#[derive(Debug)]
pub struct Played<'a, M: Model> {
    pub was: M,
    pub now: &'a M,
    pub label: Phrase,
    pub operations: &'a [M::Operation],
    pub before: &'a M::Selection,
    pub after: &'a M::Selection,
}

impl<M: Model> Session<M> {
    /// Отмечает место в истории. Следующая правка станет отдельным шагом.
    pub fn mark(&mut self) -> Mark<M> {
        if let Some(last) = self.undo.last_mut() {
            last.merge = None;
        }
        self.here()
    }

    /// Нынешнее место в истории. Следующая правка может войти в прежний шаг.
    pub fn here(&self) -> Mark<M> {
        Mark {
            document: self.id,
            state: self.next_state,
            selection: self.selection.clone(),
        }
    }

    /// Операции после метки, кроме отменённых. Правка, которая вошла в прежний
    /// шаг, возвращает его целиком.
    pub fn since(&self, mark: &Mark<M>) -> impl Iterator<Item = &M::Operation> {
        let (document, state) = (mark.document, mark.state);
        let steps = self.undo.iter().filter(move |own| own.state >= state);
        let steps = steps.filter(move |_| document == self.id);
        steps.flat_map(|own| &own.forward)
    }

    /// Шаги после метки. Отменённых среди них нет, а у чужой метки их не бывает.
    pub fn tape(&self, mark: &Mark<M>) -> Tape<M> {
        let steps = self.undo.iter().filter(|own| own.state >= mark.state);
        let steps = steps.filter(|_| mark.document == self.id);
        let mut output = Self::new(self.model.clone());
        output.undo = steps.cloned().collect();
        Tape(output)
    }
}

impl<M: Model> Tape<M> {
    pub fn is_empty(&self) -> bool {
        self.0.undo.is_empty() && self.0.redo.is_empty()
    }

    /// Возвращает документ к началу записи. `false` — модель отказалась.
    pub fn rewind(&mut self) -> bool {
        while self.0.undo() {}
        self.0.undo.is_empty()
    }

    /// Повторяет следующий шаг. `None` — шаги кончились.
    pub fn play(&mut self) -> Option<Played<'_, M>> {
        let was = self.0.model.clone();
        if !self.0.redo() {
            return None;
        }
        let entry = self.0.undo.last()?;
        Some(Played {
            was,
            now: &self.0.model,
            label: entry.label,
            operations: &entry.forward,
            before: &entry.before,
            after: &entry.after,
        })
    }
}
