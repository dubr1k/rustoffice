//! Открытый документ в одновременной правке.

mod exchange;
mod parcel;
mod sight;
mod start;

use ro_session::{Author, Event};

use crate::OpenDocument;

pub use exchange::Arrival;
pub use parcel::{BatchParcel, RecordParcel};
pub use sight::Cursor;

macro_rules! each {
    ($document:expr, $session:ident => $body:expr) => {
        match $document {
            OpenDocument::Writer(opened) => {
                let $session = &mut opened.session;
                $body
            }
            OpenDocument::Sheets(opened) => {
                let $session = &mut opened.session;
                $body
            }
            OpenDocument::Slides(opened) => {
                let $session = &mut opened.session;
                $body
            }
            OpenDocument::Markdown(opened) | OpenDocument::Latex(opened) => {
                let $session = &mut opened.session;
                $body
            }
            OpenDocument::Pdf(opened) => {
                let $session = &mut opened.session;
                $body
            }
        }
    };
}

use each;

impl OpenDocument {
    /// Выполняет правки от чужого имени: в журнале видно, кто их предложил.
    pub fn act_as<T>(&mut self, author: Author, work: impl FnOnce(&mut Self) -> T) -> T {
        each!(self, session => session.act_as(author));
        let output = work(self);
        each!(self, session => session.act_as(Author::Person));
        output
    }

    /// Журнал правок от новых к старым.
    pub fn events(&mut self) -> Vec<Event> {
        each!(self, session => session.events().rev().copied().collect())
    }

    /// Начинает помнить порядок правок, чтобы предложения, собранные на
    /// копии, можно было перенести через них.
    pub fn host(&mut self) {
        each!(self, session => if !session.is_joint() {
            session.host();
        });
    }

    /// Забывает общий порядок. Содержимое и история отмены остаются.
    pub fn leave(&mut self) {
        each!(self, session => session.leave());
    }

    /// Превращает копию документа в черновик: новое содержимое получит в нём
    /// номера, которые не займёт человек за окном.
    pub fn sketch(&mut self) {
        each!(self, session => {
            let (lane, mark) = (session.lane().draft(), session.draft_base());
            session.join(lane, mark);
        });
    }
}
