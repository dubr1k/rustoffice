mod tape;

pub use tape::{Mark, Played, Tape};

use ro_i18n::Phrase;

use crate::joint::{Joint, Sight};
use crate::journal::{Author, Deed, Event, Journal};
use crate::{DocumentId, Model, Revision, Step};

/// Группа операций, которая применяется и отменяется за один шаг.
#[derive(Debug, Clone)]
pub struct Transaction<M: Model> {
    pub label: Phrase,
    pub operations: Vec<M::Operation>,
    /// Выделение после правки. `None` оставляет текущее.
    pub selection: Option<M::Selection>,
}

impl<M: Model> Transaction<M> {
    pub fn new(label: Phrase, operations: Vec<M::Operation>) -> Self {
        Self {
            label,
            operations,
            selection: None,
        }
    }

    pub fn single(label: Phrase, operation: M::Operation) -> Self {
        Self::new(label, vec![operation])
    }

    pub fn select(mut self, selection: M::Selection) -> Self {
        self.selection = Some(selection);
        self
    }
}

/// Ключ слияния. Идущие подряд правки с одинаковым ключом образуют один шаг
/// отмены, например набор одного слова.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MergeKey(pub u64);

#[derive(Debug, Clone)]
pub(crate) struct Entry<M: Model> {
    label: Phrase,
    pub forward: Vec<M::Operation>,
    /// Обратные операции в порядке применения при отмене.
    pub inverse: Vec<M::Operation>,
    pub before: M::Selection,
    pub after: M::Selection,
    merge: Option<MergeKey>,
    /// Метка содержимого после этого шага. Нужна для признака несохранённых правок.
    pub(crate) state: u64,
}

/// Неизменяемый снимок для фоновой задачи.
#[derive(Debug, Clone)]
pub struct Snapshot<M> {
    pub document: DocumentId,
    pub revision: Revision,
    pub model: M,
}

#[derive(Debug, Clone)]
pub struct Session<M: Model> {
    id: DocumentId,
    pub(crate) model: M,
    pub(crate) selection: M::Selection,
    pub(crate) revision: Revision,
    pub(crate) undo: Vec<Entry<M>>,
    pub(crate) redo: Vec<Entry<M>>,
    base_state: u64,
    next_state: u64,
    saved_state: u64,
    /// Отметка значит только, что правки доставлены: файла с таким содержимым
    /// нет, поэтому серия набора может её перешагнуть.
    is_delivered: bool,
    /// Сколько чужих правок принято. Отмена их не убирает.
    pub(crate) drift: u64,
    saved_drift: u64,
    author: Author,
    pub(crate) journal: Journal,
    pub(crate) joint: Option<Box<Joint<M::Operation>>>,
    pub(crate) sight: Sight<M>,
}

impl<M: Model> Session<M> {
    pub fn new(model: M) -> Self {
        Self {
            id: DocumentId::next(),
            model,
            selection: M::Selection::default(),
            revision: Revision::default(),
            undo: Vec::new(),
            redo: Vec::new(),
            base_state: 0,
            next_state: 1,
            saved_state: 0,
            is_delivered: false,
            drift: 0,
            saved_drift: 0,
            author: Author::default(),
            journal: Journal::default(),
            joint: None,
            sight: Sight::default(),
        }
    }

    pub fn id(&self) -> DocumentId {
        self.id
    }

    pub fn model(&self) -> &M {
        &self.model
    }

    pub fn revision(&self) -> Revision {
        self.revision
    }

    pub fn selection(&self) -> &M::Selection {
        &self.selection
    }

    /// Меняет выделение. Документ и история при этом не затрагиваются.
    pub fn select(&mut self, selection: M::Selection) {
        self.selection = selection;
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo_label(&self) -> Option<Phrase> {
        self.undo.last().map(|entry| entry.label)
    }

    pub fn redo_label(&self) -> Option<Phrase> {
        self.redo.last().map(|entry| entry.label)
    }

    /// Число шагов, доступных для отмены.
    pub fn undo_depth(&self) -> usize {
        self.undo.len()
    }

    pub fn is_dirty(&self) -> bool {
        self.state() != self.saved_state || self.drift != self.saved_drift
    }

    /// Отмечает сохранённой ровно ту ревизию, которая была записана.
    /// Если за время записи появились новые правки, документ остаётся изменённым.
    pub fn mark_saved(&mut self, revision: Revision) -> bool {
        if revision == self.revision {
            self.saved_state = self.state();
            self.saved_drift = self.drift;
            self.is_delivered = false;
            true
        } else {
            false
        }
    }

    /// Все правки получил ведущий, терять при закрытии нечего.
    pub fn mark_delivered(&mut self) {
        self.saved_state = self.state();
        self.saved_drift = self.drift;
        self.is_delivered = true;
    }

    /// Документ отличается от своего файла, хотя правок ещё не было:
    /// например, он собран из прежней версии.
    pub fn mark_unsaved(&mut self) {
        self.saved_state = u64::MAX;
    }

    /// Кто сделает следующие правки. Имя попадает только в журнал.
    pub fn act_as(&mut self, author: Author) {
        self.author = author;
    }

    /// Журнал правок от старых к новым.
    pub fn events(&self) -> impl DoubleEndedIterator<Item = &Event> + ExactSizeIterator {
        self.journal.events()
    }

    /// Записывает правку в журнал и в общий порядок.
    fn note(
        &mut self,
        deed: Deed,
        label: Phrase,
        operations: &[M::Operation],
        back: &[M::Operation],
        undo_state: Option<u64>,
    ) {
        self.journal.add(self.author, deed, label);
        if let Some(joint) = &mut self.joint {
            let both = operations.iter().zip(back.iter().rev());
            let steps = both.map(|(forward, back)| Step {
                forward: forward.clone(),
                back: back.clone(),
            });
            let steps: Vec<_> = steps.collect();
            self.sight.pass(&steps);
            joint.add(label, steps, undo_state, deed == Deed::Undo);
        }
    }

    pub fn snapshot(&self) -> Snapshot<M> {
        Snapshot {
            document: self.id,
            revision: self.revision,
            model: self.model.clone(),
        }
    }

    /// Меняет то, что показывает модель. Содержимое документа должно остаться
    /// прежним, поэтому в историю это не попадает.
    pub fn show<T>(&mut self, change: impl FnOnce(&mut M) -> T) -> T {
        let output = change(&mut self.model);
        self.revision.bump();
        output
    }

    /// Сообщает модели то, от чего не зависят ни содержимое, ни показ,
    /// например имя того, кто правит.
    pub fn brief(&mut self, change: impl FnOnce(&mut M)) {
        change(&mut self.model);
    }

    pub fn commit(&mut self, transaction: Transaction<M>) -> Result<(), M::Error> {
        self.commit_with(transaction, None)
    }

    /// Применяет транзакцию и присоединяет её к предыдущей с тем же ключом.
    pub fn commit_merging(
        &mut self,
        transaction: Transaction<M>,
        key: MergeKey,
    ) -> Result<(), M::Error> {
        self.commit_with(transaction, Some(key))
    }

    fn commit_with(
        &mut self,
        transaction: Transaction<M>,
        merge: Option<MergeKey>,
    ) -> Result<(), M::Error> {
        if transaction.operations.is_empty() {
            if let Some(selection) = transaction.selection {
                self.selection = selection;
            }
            return Ok(());
        }
        let operations = self.model.complete(transaction.operations)?.into_iter();
        let operations: Vec<_> = operations.map(|item| self.model.seal(item)).collect();
        let inverse = self.run(&operations)?;
        self.enter(
            transaction.label,
            operations,
            inverse,
            transaction.selection,
            merge,
        );
        Ok(())
    }

    /// Записывает уже применённые операции одним шагом отмены.
    pub(crate) fn enter(
        &mut self,
        label: Phrase,
        operations: Vec<M::Operation>,
        mut inverse: Vec<M::Operation>,
        selection: Option<M::Selection>,
        merge: Option<MergeKey>,
    ) {
        let before = self.selection.clone();
        if let Some(selection) = selection {
            self.selection = selection;
        }
        let state = self.next_state;
        self.next_state += 1;
        let can_merge = merge.is_some()
            && self.redo.is_empty()
            && (self.is_delivered || self.state() != self.saved_state)
            && self.undo.last().is_some_and(|last| last.merge == merge);
        self.note(
            Deed::Edit,
            label,
            &operations,
            &inverse,
            (!can_merge).then_some(state),
        );
        self.redo.clear();
        match self.undo.last_mut().filter(|_| can_merge) {
            Some(last) => {
                last.forward.extend(operations);
                inverse.append(&mut last.inverse);
                last.inverse = inverse;
                last.after = self.selection.clone();
                last.state = state;
            }
            None => self.undo.push(Entry {
                label,
                forward: operations,
                inverse,
                before,
                after: self.selection.clone(),
                merge,
                state,
            }),
        }
        self.revision.bump();
    }

    /// Отменяет последний шаг. Возвращает `false`, если отменять нечего.
    pub fn undo(&mut self) -> bool {
        let Some(entry) = self.undo.pop() else {
            return false;
        };
        let Ok(back) = self.run(&entry.inverse) else {
            // Обратная операция получена от самой модели и обязана примениться.
            // Если модель нарушила контракт, историю сохраняем нетронутой.
            // При совместной работе место шага могла занять чужая правка,
            // тогда шаг уходит и не закрывает собой следующие.
            if self.joint.is_none() {
                self.undo.push(entry);
            }
            return false;
        };
        self.note(
            Deed::Undo,
            entry.label,
            &entry.inverse,
            &back,
            Some(entry.state),
        );
        self.selection = entry.before.clone();
        self.redo.push(entry);
        self.revision.bump();
        true
    }

    /// Повторяет отменённый шаг. Возвращает `false`, если повторять нечего.
    pub fn redo(&mut self) -> bool {
        let Some(mut entry) = self.redo.pop() else {
            return false;
        };
        let Ok(back) = self.run(&entry.forward) else {
            if self.joint.is_none() {
                self.redo.push(entry);
            }
            return false;
        };
        self.note(
            Deed::Redo,
            entry.label,
            &entry.forward,
            &back,
            Some(entry.state),
        );
        // Во время ожидания повтора место мог изменить другой участник.
        // Следующая отмена возвращает фактическое состояние перед повтором.
        entry.inverse = back;
        self.selection = entry.after.clone();
        self.undo.push(entry);
        self.revision.bump();
        true
    }

    fn state(&self) -> u64 {
        self.undo
            .last()
            .map_or(self.base_state, |entry| entry.state)
    }

    /// Применяет операции по порядку. При ошибке откатывает уже применённые.
    fn run(&mut self, operations: &[M::Operation]) -> Result<Vec<M::Operation>, M::Error> {
        let inverse = run(&mut self.model, operations);
        self.model.settle();
        inverse
    }
}

/// Применяет операции по порядку без завершения группы. Обратные операции
/// идут с конца. При ошибке модель остаётся прежней.
pub(crate) fn run<M: Model>(
    model: &mut M,
    operations: &[M::Operation],
) -> Result<Vec<M::Operation>, M::Error> {
    let mut inverse = Vec::with_capacity(operations.len());
    for operation in operations {
        match model.apply(operation) {
            Ok(back) => inverse.push(back),
            Err(error) => {
                for back in inverse.iter().rev() {
                    let restored = model.apply(back);
                    debug_assert!(restored.is_ok(), "обратная операция отклонена моделью");
                }
                return Err(error);
            }
        }
    }
    inverse.reverse();
    Ok(inverse)
}
