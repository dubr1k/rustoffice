//! Восстановление спорного шага в общем порядке ведущего.

use super::{Action, Batch, Concurrent, Lane, Order, Phrase, Record, Replacement, Session, cross};

impl<M: Concurrent> Session<M> {
    fn disputed_record(&self, id: Replacement) -> Option<&Record<M::Operation>> {
        let joint = self.joint.as_ref()?;
        if joint.scope != id.scope {
            return None;
        }
        let record = joint.after(id.place.checked_sub(1)?)?.first()?;
        (record.place == id.place && record.author != Lane::HOST).then_some(record)
    }

    /// Шаг в момент применения. Например, для подписи спорной ячейки.
    pub fn replacement_operation(&self, id: Replacement) -> Option<&M::Operation> {
        Some(&self.disputed_record(id)?.steps.get(id.step)?.forward)
    }

    /// Для старого вызова по номеру записи нельзя выбирать один из нескольких шагов.
    pub fn restore_replaced(&mut self, place: u64) -> bool {
        let Some(joint) = self.joint.as_ref() else {
            return false;
        };
        let id = Replacement {
            scope: joint.scope,
            place,
            step: 0,
            count: 1,
        };
        self.disputed_record(id).is_some_and(|r| r.steps.len() == 1) && self.restore_replacement(id)
    }

    /// Ведущий возвращает одно прежнее значение. Только он сам вычислил
    /// обратный шаг при приёме, данные об отмене из пакета не используются.
    pub fn restore_replacement(&mut self, id: Replacement) -> bool {
        let Some(record) = self.disputed_record(id) else {
            return false;
        };
        let end = id.step + id.count;
        let Some(parts) = record.steps.get(id.step..end) else {
            return false;
        };
        // Следующие шаги этой же записи могли сдвинуть адрес или повторно
        // изменить значение. Обычный advance видит лишь последующие записи.
        let mut tail = record.steps[end..].to_vec();
        let mut actions = Vec::with_capacity(parts.len());
        // При пересечении с чужим текстом одна замена делится на фрагменты.
        // Восстанавливаем их с конца и только если сохранились все адреса.
        for part in parts.iter().rev() {
            let moved = cross(
                &self.model,
                vec![part.clone().turned()],
                tail,
                Order::Second,
            );
            if !moved.losses.is_empty() || moved.own.len() != 1 {
                return false;
            }
            tail = moved.other;
            actions.push(Action {
                label: Phrase::new("Разрешение конфликта", "Resolve conflict"),
                steps: moved.own,
            });
        }
        let mut batch = Batch {
            base: id.place,
            number: 0,
            actions,
        };
        self.advance(&mut batch).is_ok()
            && batch.actions.iter().all(|part| part.steps.len() == 1)
            && self.adopt(batch).is_ok()
    }
}
