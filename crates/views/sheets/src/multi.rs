//! Дополнительные области относятся к жесту в сетке. В сеансе остаётся
//! активный прямоугольник для ввода, переходов и команд одного диапазона.
use ro_calc::Range;
use ro_session::{DocumentId, Revision};
use ro_sheets::{Selection, SheetsSession};

impl crate::SheetsView {
    /// Дополнительные области актуального выделения для строки состояния.
    pub fn additional_ranges(&self, session: &SheetsSession) -> &[Range] {
        if self.multi.owner == Some((session.id(), session.revision(), *session.selection())) {
            &self.multi.previous
        } else {
            &[]
        }
    }
}

#[derive(Default)]
pub(crate) struct MultiSelection {
    pub(crate) previous: Vec<Range>,
    owner: Option<(DocumentId, Revision, Selection)>,
}

impl MultiSelection {
    pub(crate) fn reset(&mut self) {
        self.previous.clear();
        self.owner = None;
    }

    /// Сброс при смене листа, внешнем переходе или изменении структуры книги.
    pub(crate) fn sync(&mut self, session: &SheetsSession) {
        if let Some(owner) = self.owner
            && owner != (session.id(), session.revision(), *session.selection())
        {
            self.reset();
        }
    }

    pub(crate) fn start(&mut self, session: &SheetsSession, add: bool, extend: bool) {
        self.sync(session);
        if add {
            self.previous.push(session.selection().range());
        } else if !extend {
            self.reset();
        }
    }

    pub(crate) fn track(&mut self, session: &SheetsSession) {
        if !self.previous.is_empty() {
            self.owner = Some((session.id(), session.revision(), *session.selection()));
        }
    }

    pub(crate) fn finish(&mut self, session: &SheetsSession) {
        let active = session.selection().range();
        self.previous.retain(|range| *range != active);
        if self.previous.is_empty() {
            self.reset();
        }
    }
}
