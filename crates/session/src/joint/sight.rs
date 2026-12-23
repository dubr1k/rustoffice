//! Где в документе работают другие участники и что начал набирать человек.
//!
//! Места относятся к документу на экране и сдвигаются вместе с ним, но не
//! сразу, а когда о них спросят: шаги для этого копятся.

use super::{Concurrent, Lane, Step};
use crate::{Model, Session};

/// Столько непросмотренных шагов копится у вкладки, которую не показывают.
/// Дальше проще забыть места: участники пришлют их заново.
const MAX_PASSED: usize = 5000;

/// Место, на котором человек начал ввод, ещё не вошедший в документ.
#[derive(Debug, Clone, PartialEq)]
pub struct Held<S> {
    pub selection: S,
    /// Место удалил другой участник.
    pub is_gone: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct Sight<M: Model> {
    guests: Vec<(Lane, M::Selection)>,
    held: Option<Held<M::Selection>>,
    /// Своё место, каким его сейчас видят другие.
    told: Option<M::Selection>,
    passed: Vec<Step<M::Operation>>,
}

impl<M: Model> Default for Sight<M> {
    fn default() -> Self {
        Self {
            guests: Vec::new(),
            held: None,
            told: None,
            passed: Vec::new(),
        }
    }
}

impl<M: Model> Sight<M> {
    /// Документ на экране изменился на эти шаги.
    pub fn pass(&mut self, steps: &[Step<M::Operation>]) {
        if self.guests.is_empty() && self.held.is_none() && self.told.is_none() {
            return;
        }
        if self.passed.len() + steps.len() > MAX_PASSED {
            self.guests.clear();
            self.told = None;
            // Начатый ввод забывать нельзя, его место проверит человек.
            if let Some(held) = &mut self.held {
                held.is_gone = true;
            }
            return self.passed.clear();
        }
        self.passed.extend_from_slice(steps);
    }
}

fn moved<M: Concurrent>(model: &M, selection: &mut M::Selection, step: &Step<M::Operation>) {
    if let Some(next) = model.follow(selection, step) {
        *selection = next;
    }
}

impl<M: Concurrent> Session<M> {
    fn look(&mut self) {
        for step in std::mem::take(&mut self.sight.passed) {
            for (_, selection) in &mut self.sight.guests {
                moved(&self.model, selection, &step);
            }
            if let Some(held) = &mut self.sight.held {
                held.is_gone |= self.model.is_gone(&held.selection, &step);
                moved(&self.model, &mut held.selection, &step);
            }
            if let Some(told) = &mut self.sight.told {
                moved(&self.model, told, &step);
            }
        }
    }

    /// Своё выделение для других участников и число общих записей, к которым
    /// оно относится. `None` — есть правки, которых ведущий ещё не видел, и
    /// место он понял бы неверно.
    pub fn cursor(&self) -> Option<(u64, &M::Selection)> {
        let joint = self.joint.as_ref()?;
        (!joint.has_unsent()).then_some((joint.seen(), &self.selection))
    }

    /// Своё место сообщено другим участникам.
    pub fn tell_place(&mut self) {
        self.look();
        self.sight.told = Some(self.selection.clone());
    }

    /// Видят ли другие своё место там, где оно есть. Они сдвигают его вместе
    /// с правками, а само выделение могло остаться: после вставки строки
    /// выбрана та же ячейка.
    pub fn is_place_known(&mut self) -> bool {
        self.look();
        self.sight.told.as_ref() == Some(&self.selection)
    }

    /// Запоминает, где работает участник. `base` — сколько общих записей было
    /// в его документе. `None` вместо места — оно неизвестно.
    pub fn place_guest(&mut self, guest: Lane, base: u64, selection: Option<M::Selection>) {
        self.look();
        self.sight.guests.retain(|own| own.0 != guest);
        let Some(joint) = &self.joint else { return };
        let missed = joint.missed_by(guest, base);
        let (Some(mut selection), Some(missed)) = (selection, missed) else {
            return;
        };
        for step in &missed {
            moved(&self.model, &mut selection, step);
        }
        self.sight.guests.push((guest, selection));
    }

    /// Где работают остальные участники.
    pub fn guests(&mut self) -> &[(Lane, M::Selection)] {
        self.look();
        &self.sight.guests
    }

    /// Просит следить за местом начатого ввода. `None` — ввод закончен.
    pub fn hold(&mut self, selection: Option<M::Selection>) {
        self.sight.held = selection.map(|selection| Held {
            selection,
            is_gone: false,
        });
    }

    /// Место начатого ввода с учётом чужих правок.
    pub fn held(&mut self) -> Option<&Held<M::Selection>> {
        self.look();
        self.sight.held.as_ref()
    }
}
