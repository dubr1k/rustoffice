//! Сеанс документа в совместной работе.

use std::sync::Arc;

use ro_i18n::Phrase;

use super::carry::cross;
use super::sight::Sight;
use super::trail::Trail;
use super::{
    Action, Batch, Clash, Concurrent, JointError, Lane, Loss, Order, Record, Replacement, Step,
};
use crate::history::{Entry, run};
use crate::journal::{Author, Deed};
use crate::{Model, Session};

/// Столько записей помнит документ, если не попросить больше.
const MAX_RECORDS: usize = 20_000;

/// Название пустой правки.
const NOTHING: Phrase = Phrase::new("Правка", "Edit");

type Steps<M> = Vec<Step<<M as Model>::Operation>>;

mod pending;
mod resolution;
use pending::{Pending, Queued};

#[derive(Debug, Clone)]
pub(crate) struct Joint<O> {
    /// У новой совместной сессии номера записей снова начинаются с единицы.
    scope: crate::DocumentId,
    lane: Lane,
    /// Сколько общих записей уже в документе.
    seen: u64,
    /// Общий порядок. Хранит его только ведущий.
    records: Option<Vec<Arc<Record<O>>>>,
    /// Сколько самых старых записей уже забыто.
    forgotten: u64,
    max_records: usize,
    pending: Vec<Pending<O>>,
    /// Первая из неподтверждённых правок уже в пути.
    is_sent: bool,
    next_number: u64,
    /// След участника. У ведущего вместо него сами записи.
    trail: Trail<O>,
}

impl<O: Clone> Joint<O> {
    fn new(lane: Lane, seen: u64, records: Option<Vec<Arc<Record<O>>>>) -> Self {
        Self {
            scope: crate::DocumentId::next(),
            lane,
            seen,
            records,
            forgotten: seen,
            max_records: MAX_RECORDS,
            pending: Vec::new(),
            is_sent: false,
            next_number: 1,
            trail: Trail::default(),
        }
    }

    pub fn seen(&self) -> u64 {
        self.seen
    }

    /// Есть ли свои правки, которые ещё не отправлены.
    pub fn has_unsent(&self) -> bool {
        self.pending.len() > usize::from(self.is_sent)
    }

    /// Шаги, которых участник не видел, когда сообщал своё место. У ведущего
    /// это чужие для него записи, у другого участника — свои правки, которых
    /// нет в общем порядке. `None` — записи уже забыты.
    pub fn missed_by(&self, guest: Lane, base: u64) -> Option<Vec<Step<O>>> {
        if self.records.is_none() {
            let own = self.pending.iter().flat_map(Pending::steps);
            return Some(own.cloned().collect());
        }
        let missed = self.after(base)?.iter().filter(|own| own.author != guest);
        Some(missed.flat_map(|own| own.steps.iter().cloned()).collect())
    }

    /// Место на экране, от которого отсчитывается черновик.
    fn mark(&self) -> u64 {
        match self.records {
            Some(_) => self.seen,
            None => self.trail.end(),
        }
    }

    /// Что изменилось на экране после этого места.
    fn changes_after(&self, mark: u64) -> Option<Vec<Step<O>>> {
        if self.records.is_none() {
            return self.trail.after(mark);
        }
        let missed = self.after(mark)?.iter();
        Some(missed.flat_map(|own| own.steps.iter().cloned()).collect())
    }

    fn keep(&mut self, record: Arc<Record<O>>) {
        let Some(records) = &mut self.records else {
            return;
        };
        if records.len() >= self.max_records {
            let gone = records.len() / 2;
            records.drain(..gone);
            self.forgotten += gone as u64;
        }
        records.push(record);
    }

    /// Записи после первых `seen`. `None` — часть из них уже забыта.
    fn after(&self, seen: u64) -> Option<&[Arc<Record<O>>]> {
        let from = seen.checked_sub(self.forgotten)?;
        self.records.as_ref()?.get(usize::try_from(from).ok()?..)
    }

    /// Запоминает правку, которую только что сделал человек.
    pub fn add(&mut self, label: Phrase, steps: Vec<Step<O>>, state: Option<u64>, is_undo: bool) {
        let number = self.next_number;
        self.next_number += 1;
        if self.records.is_none() {
            self.trail.add(steps.clone());
            let action = Queued {
                state,
                is_undo,
                edit: Action { label, steps },
            };
            // Ещё не отправленную правку и её отмену снимаем вместе.
            if self.has_unsent()
                && let Some(last) = self.pending.last()
                && let [previous] = last.actions.as_slice()
                && previous.cancels(&action)
            {
                self.pending.pop();
                return;
            }
            return self.pending.push(Pending {
                number,
                actions: vec![action],
            });
        }
        self.seen += 1;
        self.keep(Arc::new(Record {
            place: self.seen,
            author: self.lane,
            number,
            label,
            steps,
        }));
    }
}

/// Что дала чужая правка.
#[derive(Debug, Clone, PartialEq)]
pub struct Received<O> {
    /// Запись общего порядка. Есть только у ведущего.
    pub record: Option<Arc<Record<O>>>,
    pub clashes: Vec<Clash>,
    /// Документ на экране изменился.
    pub has_changes: bool,
}

impl<O> Received<O> {
    fn quiet(record: Option<Arc<Record<O>>>) -> Self {
        Self {
            record,
            clashes: Vec::new(),
            has_changes: false,
        }
    }
}

impl<M: Concurrent> Session<M> {
    /// Начинает общий порядок с нынешнего состояния документа.
    pub fn host(&mut self) {
        self.model.take_lane(Lane::HOST);
        self.joint = Some(Box::new(Joint::new(Lane::HOST, 0, Some(Vec::new()))));
        self.sight = Sight::default();
    }

    /// Меняет число записей, которые помнит ведущий. Кто отстал сильнее,
    /// получает документ заново.
    pub fn keep_records(&mut self, limit: usize) {
        if let Some(joint) = &mut self.joint {
            joint.max_records = limit.max(2);
        }
    }

    /// Становится участником. `seen` — сколько общих записей уже в документе.
    pub fn join(&mut self, lane: Lane, seen: u64) {
        self.model.take_lane(lane);
        self.joint = Some(Box::new(Joint::new(lane, seen, None)));
        self.sight = Sight::default();
    }

    /// Возвращает документ к обычной правке. Содержимое не меняется.
    pub fn leave(&mut self) {
        self.model.take_lane(Lane::HOST);
        self.joint = None;
        self.sight = Sight::default();
    }

    /// Копия этого документа для участника на этом же компьютере. Её правки
    /// возвращает [`Session::accept`]. Без общего порядка — `None`.
    pub fn fork(&self, lane: Lane) -> Option<Self> {
        let seen = self.joint.as_ref()?.seen;
        let mut output = Self::new(self.model.clone());
        output.selection = self.selection.clone();
        output.join(lane, seen);
        Some(output)
    }

    pub fn is_joint(&self) -> bool {
        self.joint.is_some()
    }

    pub fn lane(&self) -> Lane {
        self.joint.as_ref().map_or(Lane::HOST, |own| own.lane)
    }

    /// Сколько общих записей уже в документе.
    pub fn seen(&self) -> u64 {
        self.joint.as_ref().map_or(0, |own| own.seen)
    }

    /// Место, от которого отсчитывается черновик предложения.
    pub fn draft_base(&self) -> u64 {
        self.joint.as_ref().map_or(0, |own| own.mark())
    }

    /// Есть ли свои правки, которых ведущий ещё не подтвердил.
    pub fn has_pending(&self) -> bool {
        self.joint
            .as_ref()
            .is_some_and(|own| !own.pending.is_empty())
    }

    /// Общие записи после первых `seen`. `None` — это не ведущий или часть
    /// записей он уже забыл.
    pub fn records_after(&self, seen: u64) -> Option<&[Arc<Record<M::Operation>>]> {
        self.joint.as_ref()?.after(seen)
    }

    /// Правки для отправки ведущему. Следующие ждут ответа на эти.
    pub fn next_batch(&mut self) -> Option<Batch<M::Operation>> {
        let joint = self.joint.as_mut()?;
        if joint.is_sent || joint.pending.is_empty() {
            return None;
        }
        let mut rest = std::mem::take(&mut joint.pending).into_iter();
        let mut first = rest.next()?;
        for own in rest {
            first.actions.extend(own.actions);
        }
        joint.pending.push(first);
        joint.is_sent = true;
        self.sent_batch()
    }

    /// Правки, которые уже отправлены, но не подтверждены. После обрыва связи
    /// их отправляют ещё раз: ведущий узнает повтор по номеру.
    pub fn sent_batch(&self) -> Option<Batch<M::Operation>> {
        let joint = self.joint.as_ref()?;
        let first = joint.pending.first().filter(|_| joint.is_sent)?;
        Some(Batch {
            number: first.number,
            base: joint.seen,
            actions: first
                .actions
                .iter()
                .map(|action| action.edit.clone())
                .collect(),
        })
    }

    /// Ведущий принимает правки участника и ставит их в общий порядок.
    pub fn accept(
        &mut self,
        author: Lane,
        batch: Batch<M::Operation>,
    ) -> Result<Received<M::Operation>, JointError> {
        let joint = self.joint.as_ref().ok_or(JointError::Alone)?;
        let records = joint.records.as_ref().ok_or(JointError::Alone)?;
        let is_known = |own: &&Arc<Record<_>>| own.author == author && own.number >= batch.number;
        if let Some(known) = records.iter().rev().find(is_known) {
            return Ok(Received::quiet(Some(Arc::clone(known))));
        }
        let missed = joint.after(batch.base).ok_or(JointError::Forgotten)?;
        let missed = missed.iter().flat_map(|own| own.steps.iter().cloned());
        let missed: Vec<_> = missed.collect();
        let label = batch.actions.last().map_or(NOTHING, |own| own.label);
        let mut clashes = Vec::new();
        let actions = self.model.aside(|model| {
            let mut missed = missed;
            let mut done = batch.actions;
            let mut first = Replacement {
                scope: joint.scope,
                place: joint.seen + 1,
                step: 0,
                count: 1,
            };
            for own in &mut done {
                missed = replay(
                    model,
                    own,
                    missed,
                    author,
                    &mut clashes,
                    Order::Second,
                    Some(first),
                );
                first.step += own.steps.len();
            }
            model.settle();
            done
        });
        let steps: Vec<_> = actions.into_iter().flat_map(|own| own.steps).collect();
        let Some(joint) = &mut self.joint else {
            return Err(JointError::Alone);
        };
        joint.seen += 1;
        let record = Arc::new(Record {
            place: joint.seen,
            author,
            number: batch.number,
            label,
            steps: steps.clone(),
        });
        joint.keep(Arc::clone(&record));
        let has_changes = !steps.is_empty();
        self.met(author, label, steps);
        Ok(Received {
            record: Some(record),
            clashes,
            has_changes,
        })
    }

    /// Переносит черновик, собранный на копии этого документа, через правки,
    /// которые появились с тех пор. Что не сошлось, говорит ошибка.
    pub fn advance(&self, batch: &mut Batch<M::Operation>) -> Result<(), Loss> {
        let joint = self.joint.as_ref();
        let missed = joint.and_then(|own| own.changes_after(batch.base));
        let missed = missed.ok_or(Loss::Rejected)?;
        if missed.is_empty() {
            return Ok(());
        }
        let mut missed = missed;
        let mut loss = None;
        for own in &mut batch.actions {
            let steps = std::mem::take(&mut own.steps);
            let met = cross(&self.model, steps, missed, Order::Second);
            (own.steps, missed) = (met.own, met.other);
            loss = loss.or(met.losses.first().copied());
        }
        batch.base = self.draft_base();
        loss.map_or(Ok(()), Err)
    }

    /// Применяет перенесённый черновик одним шагом отмены, как свою правку.
    pub fn adopt(&mut self, mut batch: Batch<M::Operation>) -> Result<(), Loss> {
        self.advance(&mut batch)?;
        let label = batch.actions.last().map_or(NOTHING, |own| own.label);
        let steps = batch.actions.into_iter().flat_map(|own| own.steps);
        let operations: Vec<_> = steps.map(|own| own.forward).collect();
        let back = self.model.aside(|model| {
            let back = run(model, &operations);
            model.settle();
            back
        });
        let back = back.map_err(|_| Loss::Rejected)?;
        self.enter(label, operations, back, None, None);
        Ok(())
    }

    /// Участник получает следующую запись общего порядка.
    pub fn receive(
        &mut self,
        record: &Record<M::Operation>,
    ) -> Result<Received<M::Operation>, JointError> {
        let joint = self.joint.as_mut().ok_or(JointError::Alone)?;
        if joint.records.is_some() {
            return Err(JointError::Alone);
        }
        if record.place <= joint.seen {
            return Ok(Received::quiet(None));
        }
        if record.place != joint.seen + 1 {
            return Err(JointError::Gap);
        }
        joint.seen += 1;
        let first = joint.pending.first();
        let first = first.filter(|own| record.author == joint.lane && own.number == record.number);
        let is_own = first.is_some();
        let incoming = record.steps.iter().map(|own| &own.forward);
        if first.is_some_and(|own| own.steps().map(|own| &own.forward).eq(incoming.clone())) {
            joint.pending.remove(0);
            joint.is_sent = false;
            return Ok(Received::quiet(None));
        }
        let incoming: Vec<_> = incoming.cloned().collect();
        let mut pending = std::mem::take(&mut joint.pending);
        let back = pending.iter().rev();
        let back = back.flat_map(|own| own.steps().rev().map(|step| step.back.clone()));
        let back: Vec<_> = back.collect();
        let lane = joint.lane;
        let mut clashes = Vec::new();
        if is_own {
            // Ведущий перенёс правку иначе: верной считается его запись.
            let own = pending.remove(0);
            joint.is_sent = false;
            if own.steps().count() > record.steps.len() {
                clashes.push(Clash {
                    loss: Loss::Rejected,
                    label: record.label,
                    author: lane,
                    replacement: None,
                });
            }
        }
        let sent = joint.is_sent;
        let rebased = self.model.aside(|model| {
            run(model, &back).map_err(|_| JointError::Diverged)?;
            let applied = run(model, &incoming).map_err(|_| JointError::Diverged)?;
            let mut shown = paired(incoming, applied);
            if is_own {
                shown.clear();
            }
            let rebased = pending::rebase(
                model,
                &mut pending,
                sent,
                &mut self.undo,
                shown,
                lane,
                &mut clashes,
            )?;
            model.settle();
            Ok(rebased)
        });
        let pending::Rebased {
            shown,
            split,
            base_steps,
        } = rebased?;
        if let Some(joint) = &mut self.joint {
            // Отправленная правка остаётся и пустой: её подтверждения ждут.
            let is_sent = joint.is_sent;
            let mut index = 0;
            pending.retain_mut(|own| {
                index += 1;
                own.actions.retain(|own| !own.edit.steps.is_empty());
                !own.actions.is_empty() || is_sent && index == 1
            });
            joint.pending = pending;
            match is_own {
                true => joint.trail.cut(),
                false => joint.trail.add(shown.clone()),
            }
        }
        let recent = self.undo.split_off(split);
        let steps = base_steps.unwrap_or_else(|| shown.clone());
        if !steps.is_empty() {
            slide(&self.model, &mut self.undo, steps, false);
        }
        self.undo
            .extend(recent.into_iter().filter(|entry| !entry.forward.is_empty()));
        if is_own {
            self.revision.bump();
        } else if shown.is_empty() && !record.steps.is_empty() {
            // На экране та же ячейка, но отмена теперь вернёт другое
            // значение. Снимки предложений тоже требуют перепроверки.
            self.drift += 1;
            self.revision.bump();
        } else {
            self.received(record.author, record.label, shown);
        }
        Ok(Received {
            record: None,
            clashes,
            has_changes: true,
        })
    }

    /// Учитывает чужие шаги, которые уже видны в документе: сдвигает
    /// выделение и то, что вернут отмена и повтор.
    fn met(&mut self, author: Lane, label: Phrase, steps: Steps<M>) {
        if !steps.is_empty() {
            slide(&self.model, &mut self.undo, steps.clone(), false);
        }
        self.received(author, label, steps);
    }

    fn received(&mut self, author: Lane, label: Phrase, steps: Steps<M>) {
        if steps.is_empty() {
            return;
        }
        follow(&self.model, &mut self.selection, &steps);
        self.sight.pass(&steps);
        slide(&self.model, &mut self.redo, steps, true);
        self.journal.add(Author::Guest(author), Deed::Edit, label);
        self.drift += 1;
        self.revision.bump();
    }
}

/// Переносит действие через чужие шаги и применяет его. Возвращает чужие шаги
/// для следующего действия. Если применить не удалось, от действия ничего не
/// остаётся.
fn replay<M: Concurrent>(
    model: &mut M,
    own: &mut Action<M::Operation>,
    other: Steps<M>,
    author: Lane,
    clashes: &mut Vec<Clash>,
    order: Order,
    first: Option<Replacement>,
) -> Steps<M> {
    let steps = std::mem::take(&mut own.steps);
    let before = other.clone();
    let met = cross(&*model, steps, other, order);
    let operations: Vec<_> = met.own.into_iter().map(|own| own.forward).collect();
    match run(model, &operations) {
        Ok(back) => {
            let mut summary = self::clashes(&met.losses, own.label, author);
            if let Some(first) = first
                && !met.replacements.is_empty()
            {
                summary.retain(|clash| clash.loss != Loss::Replaced);
                summary.extend(met.replacements.into_iter().map(|range| Clash {
                    label: own.label,
                    author,
                    loss: Loss::Replaced,
                    replacement: range.map(|span| Replacement {
                        step: first.step + span.start,
                        count: span.len(),
                        ..first
                    }),
                }));
            }
            clashes.extend(summary);
            own.steps = paired(operations, back);
            met.other
        }
        Err(_) => {
            clashes.extend(self::clashes(&[Loss::Rejected], own.label, author));
            before
        }
    }
}

fn clashes(losses: &[Loss], label: Phrase, author: Lane) -> Vec<Clash> {
    let mut output: Vec<Clash> = Vec::new();
    for loss in losses {
        let own = Clash {
            loss: *loss,
            replacement: None,
            label,
            author,
        };
        // Одна причина на правку: шагов в ней бывает много.
        if !output.contains(&own) {
            output.push(own);
        }
    }
    output
}

/// Соединяет операции с обратными, которые [`run`] вернул с конца.
pub(crate) fn paired<O>(operations: Vec<O>, back: Vec<O>) -> Vec<Step<O>> {
    let back = back.into_iter().rev();
    let both = operations.into_iter().zip(back);
    both.map(|(forward, back)| Step { forward, back }).collect()
}

fn follow<M: Concurrent>(model: &M, selection: &mut M::Selection, steps: &[Step<M::Operation>]) {
    for step in steps {
        if let Some(moved) = model.follow(selection, step) {
            *selection = moved;
        }
    }
}

/// Переносит шаги истории через чужие. Верхний шаг встречает их первым, а до
/// нижних они доходят уже сквозь него.
fn slide<M: Concurrent>(
    model: &M,
    entries: &mut Vec<Entry<M>>,
    mut other: Steps<M>,
    is_redo: bool,
) {
    for entry in entries.iter_mut().rev() {
        let forward = std::mem::take(&mut entry.forward);
        let back = std::mem::take(&mut entry.inverse);
        let mut steps = paired(forward, back);
        if !is_redo {
            steps.reverse();
            steps = steps.into_iter().map(Step::turned).collect();
        }
        follow(model, &mut entry.before, &other);
        follow(model, &mut entry.after, &other);
        // Повтор — новая явная правка поверх текущего содержимого.
        let order = if is_redo { Order::Second } else { Order::First };
        let met = cross(model, steps, other, order);
        other = met.other;
        let (mut first, mut second): (Vec<_>, Vec<_>) = met
            .own
            .into_iter()
            .map(|own| (own.forward, own.back))
            .unzip();
        second.reverse();
        if !is_redo {
            std::mem::swap(&mut first, &mut second);
        }
        (entry.forward, entry.inverse) = (first, second);
    }
    entries.retain(|own| !own.forward.is_empty());
}
