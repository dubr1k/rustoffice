//! Журнал правок: кто, когда и что сделал с открытым документом.

use std::collections::VecDeque;
use std::time::SystemTime;

use ro_i18n::Phrase;

use crate::Lane;

/// Более старые записи журнала уходят.
const MAX_EVENTS: usize = 2000;

/// Кто правит документ.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Author {
    /// Человек за этим окном.
    #[default]
    Person,
    /// Помощник, чьё предложение принял человек.
    Assistant,
    /// Внешний агент, чьё предложение принял человек.
    Agent,
    Macro,
    /// Другой участник совместной работы.
    Guest(Lane),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Deed {
    Edit,
    Undo,
    Redo,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Event {
    pub author: Author,
    pub deed: Deed,
    pub label: Phrase,
    pub at: SystemTime,
    /// Сколько правок подряд вошло в эту запись, например при наборе.
    pub count: u32,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Journal(VecDeque<Event>);

impl Journal {
    pub fn add(&mut self, author: Author, deed: Deed, label: Phrase) {
        let at = SystemTime::now();
        if let Some(last) = self.0.back_mut()
            && (last.author, last.deed, last.label) == (author, deed, label)
        {
            last.at = at;
            last.count = last.count.saturating_add(1);
            return;
        }
        if self.0.len() == MAX_EVENTS {
            self.0.pop_front();
        }
        self.0.push_back(Event {
            author,
            deed,
            label,
            at,
            count: 1,
        });
    }

    pub fn events(&self) -> impl DoubleEndedIterator<Item = &Event> + ExactSizeIterator {
        self.0.iter()
    }
}
