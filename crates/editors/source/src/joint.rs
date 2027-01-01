//! Одновременная правка исходного текста.

use ro_session::{Carried, Concurrent, Loss, Order, Step, splice};

use crate::{Operation, Selection, Source};

impl Concurrent for Source {
    fn carry(
        &self,
        own: &Step<Operation>,
        over: &Step<Operation>,
        order: Order,
    ) -> Carried<Operation> {
        let (own, over) = (&own.forward, &over.forward);
        let (mine, theirs) = (&own.range, &over.range);
        if mine.end < theirs.start {
            return Carried::Same;
        }
        let parts = splice(mine, own.with.len(), theirs, over.with.len(), order).into_iter();
        let parts = parts.map(|(range, has_text)| Operation {
            range,
            with: if has_text {
                own.with.clone()
            } else {
                String::new()
            },
        });
        // Обе стороны заменили одни и те же слова: остаются оба варианта.
        let is_overlap = mine.start < theirs.end && theirs.start < mine.end;
        match is_overlap && !own.with.is_empty() && !over.with.is_empty() {
            true => Carried::Clash(Loss::Replaced, parts.collect()),
            false => Carried::Moved(parts.collect()),
        }
    }

    fn follow(&self, selection: &Selection, over: &Step<Operation>) -> Option<Selection> {
        let Operation { range, with } = &over.forward;
        let moved = |at: usize| match at {
            at if at <= range.start => at,
            at if at >= range.end => at - range.len() + with.len(),
            _ => range.start + with.len(),
        };
        let next = Selection {
            anchor: moved(selection.anchor),
            head: moved(selection.head),
        };
        (next != *selection).then_some(next)
    }
}

#[cfg(test)]
mod tests {
    use ro_i18n::Phrase;
    use ro_session::Lane;

    use super::*;
    use crate::{SourceSession, SourceTransaction};

    fn typed(session: &mut SourceSession, at: usize, text: &str) {
        let operation = Operation {
            range: at..at,
            with: text.into(),
        };
        let label = Phrase::new("Ввод", "Typing");
        let typed = SourceTransaction::single(label, operation);
        session.commit(typed).unwrap();
    }

    #[test]
    fn two_people_reach_the_same_text() {
        let mut host = SourceSession::new(Source::new("один три"));
        host.host();
        let mut guest = host.fork(Lane::new(1).unwrap()).unwrap();
        typed(&mut host, 0, "ноль ");
        typed(&mut guest, "один ".len(), "два ");
        let batch = guest.next_batch().unwrap();
        host.accept(guest.lane(), batch.clone()).unwrap();
        for own in host.records_after(guest.seen()).unwrap() {
            guest.receive(own).unwrap();
        }
        assert_eq!(host.model().text(), "ноль один два три");
        assert_eq!(guest.model().text(), host.model().text());
        assert_eq!((guest.seen(), guest.has_pending()), (2, false));
        // Повтор той же правки после обрыва ничего не меняет.
        assert!(!host.accept(guest.lane(), batch).unwrap().has_changes);
        // Отмена убирает только свою правку.
        assert!(guest.undo());
        assert_eq!(guest.model().text(), "ноль один три");
    }

    #[test]
    fn resolving_a_split_replacement_restores_both_parts_without_touching_the_next_word() {
        let mut host = SourceSession::new(Source::new("abcde xyz"));
        host.host();
        let mut guest = host.fork(Lane::new(1).unwrap()).unwrap();
        let change = |range, text: &str| Operation {
            range,
            with: text.into(),
        };
        let label = Phrase::new("Замена", "Replace");
        host.commit(SourceTransaction::new(
            label,
            vec![change(1..2, "B"), change(6..7, "X")],
        ))
        .unwrap();
        guest
            .commit(SourceTransaction::new(
                label,
                vec![change(6..7, "Y"), change(0..3, "Q")],
            ))
            .unwrap();
        let arrival = host
            .accept(guest.lane(), guest.next_batch().unwrap())
            .unwrap();
        assert_eq!(host.model().text(), "QBde XYyz");
        assert_eq!(arrival.clashes.len(), 2);
        let id = arrival.clashes[1].replacement.unwrap();
        assert!(host.restore_replacement(id));
        for record in host.records_after(guest.seen()).unwrap() {
            guest.receive(record).unwrap();
        }
        assert_eq!(host.model().text(), "aBcde XYyz");
        assert_eq!(guest.model().text(), host.model().text());
        assert!(host.undo());
        assert_eq!(host.model().text(), "QBde XYyz");
    }
}
