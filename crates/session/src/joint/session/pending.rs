//! Перенос локальной очереди и её шагов отмены через полученную запись.

use super::{
    Action, Clash, Concurrent, Entry, JointError, Lane, Order, Step, Steps, follow, paired, replay,
    run,
};

/// Метка истории и направление остаются в этом окне, по сети уходит только edit.
#[derive(Debug, Clone)]
pub(super) struct Queued<O> {
    pub state: Option<u64>,
    pub is_undo: bool,
    pub edit: Action<O>,
}

impl<O> Queued<O> {
    pub fn cancels(&self, other: &Self) -> bool {
        self.state.is_some() && self.state == other.state && self.is_undo != other.is_undo
    }
}

#[derive(Debug, Clone)]
pub(super) struct Pending<O> {
    pub number: u64,
    pub actions: Vec<Queued<O>>,
}

impl<O> Pending<O> {
    pub fn steps(&self) -> impl DoubleEndedIterator<Item = &Step<O>> {
        self.actions.iter().flat_map(|own| own.edit.steps.iter())
    }
}

pub(super) struct Rebased<M: Concurrent> {
    pub shown: Steps<M>,
    /// До этого шага история переносится обычным образом. Для остальных
    /// точные обратные действия уже вычислены на новой версии документа.
    pub split: usize,
    pub base_steps: Option<Steps<M>>,
}

pub(super) fn rebase<M: Concurrent>(
    model: &mut M,
    pending: &mut [Pending<M::Operation>],
    is_sent: bool,
    undo: &mut [Entry<M>],
    mut shown: Steps<M>,
    lane: Lane,
    clashes: &mut Vec<Clash>,
) -> Result<Rebased<M>, JointError> {
    let sent = if is_sent {
        pending.first().map_or(0, |batch| batch.actions.len())
    } else {
        0
    };
    let mut actions: Vec<_> = pending
        .iter_mut()
        .flat_map(|batch| &mut batch.actions)
        .collect();
    // Отмены идут с конца единственного уже отправленного пакета.
    let cancelled = actions[..sent]
        .iter()
        .rev()
        .zip(&actions[sent..])
        .take_while(|(a, b)| a.cancels(b))
        .count();
    let (prefix, rest) = actions.split_at_mut(sent - cancelled);
    let (pairs, suffix) = rest.split_at_mut(cancelled * 2);
    let total = prefix.len() + suffix.len();
    let count = prefix
        .iter()
        .chain(suffix.iter())
        .rev()
        .zip(undo.iter().rev())
        .take_while(|(action, entry)| !action.is_undo && action.state == Some(entry.state))
        .count();
    let split = undo.len() - count;
    let mut base_steps = None;
    let mut index = 0usize;
    for (sent, block) in [(true, prefix), (false, suffix)] {
        if !sent && !pairs.is_empty() {
            rebase_cancelled(model, pairs, shown.clone(), lane, clashes)?;
        }
        for action in block {
            let mut entry = index
                .checked_sub(total - count)
                .map(|i| &mut undo[split + i]);
            index += 1;
            if let Some(entry) = entry.as_deref_mut() {
                base_steps.get_or_insert_with(|| shown.clone());
                follow(model, &mut entry.before, &shown);
            }
            // Неотправленная отмена не должна затирать запись, которая
            // пришла после подтверждения отменяемого действия.
            let order = if !sent && action.is_undo {
                Order::First
            } else {
                Order::Second
            };
            let own = &mut action.edit;
            shown = replay(model, own, shown, lane, clashes, order, None);
            if let Some(entry) = entry {
                follow(model, &mut entry.after, &shown);
                entry.forward = own.steps.iter().map(|step| step.forward.clone()).collect();
                entry.inverse = own
                    .steps
                    .iter()
                    .rev()
                    .map(|step| step.back.clone())
                    .collect();
            }
        }
    }
    Ok(Rebased {
        shown,
        split,
        base_steps,
    })
}

/// Отправленную правку уже нельзя вычеркнуть. Сначала переносим её
/// так же, как ведущий, затем получаем точные отмены в обратном порядке.
/// На экране они взаимно уничтожаются, поэтому перенос через пару не нужен.
fn rebase_cancelled<M: Concurrent>(
    model: &mut M,
    pairs: &mut [&mut Queued<M::Operation>],
    mut shown: Steps<M>,
    lane: Lane,
    clashes: &mut Vec<Clash>,
) -> Result<(), JointError> {
    let (sent, undone) = pairs.split_at_mut(pairs.len() / 2);
    for own in &mut *sent {
        shown = replay(
            model,
            &mut own.edit,
            shown,
            lane,
            clashes,
            Order::Second,
            None,
        );
    }
    for (forward, inverse) in sent.iter().rev().zip(undone) {
        let steps = forward
            .edit
            .steps
            .iter()
            .rev()
            .map(|step| step.back.clone())
            .collect::<Vec<_>>();
        let back = run(model, &steps).map_err(|_| JointError::Diverged)?;
        inverse.edit.steps = paired(steps, back);
    }
    Ok(())
}
