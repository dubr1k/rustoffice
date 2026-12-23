//! Правки и выделение книги, которые сделал человек, становятся событиями.

use ro_documents::OpenDocument;
use ro_session::{Mark, Revision};
use ro_sheets::{Selection, SheetsSession, Workbook};

use crate::Occasion;
use crate::excel::occasions;

/// Последнее известное состояние книги.
#[derive(Debug, Clone)]
pub struct Watch {
    mark: Mark<Workbook>,
    revision: Revision,
    /// Сколько было правок структуры.
    age: usize,
}

impl Watch {
    /// Начинает наблюдение с нынешнего состояния. `None` — это не книга:
    /// событий правки нет ни у текстов, ни у презентаций.
    pub fn start(document: &OpenDocument) -> Option<Self> {
        let OpenDocument::Sheets(own) = document else {
            return None;
        };
        Some(Self::of(&own.session))
    }

    fn of(session: &SheetsSession) -> Self {
        Self {
            mark: session.here(),
            revision: session.revision(),
            age: session.model().structure().len(),
        }
    }

    fn selection(&self) -> &Selection {
        &self.mark.selection
    }

    /// Что изменилось с прошлого раза. Отмена и повтор событий не дают: иначе
    /// ответ на них стёр бы шаги, которые человек возвращает.
    pub fn notice(&mut self, document: &OpenDocument) -> Vec<Occasion> {
        let OpenDocument::Sheets(own) = document else {
            return Vec::new();
        };
        let session = &own.session;
        let (before, now) = (*self.selection(), *session.selection());
        if session.revision() == self.revision && before == now {
            return Vec::new();
        }
        let mut output = occasions(session.since(&self.mark), session.model(), self.age);
        if before.sheet != now.sheet {
            output.push(Occasion::Left(before.sheet));
            output.push(Occasion::Entered(now.sheet));
        } else if before.range() != now.range() {
            output.push(Occasion::Selected(now.sheet, vec![now.range()]));
        }
        *self = Self::of(session);
        output
    }
}
