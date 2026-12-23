//! Проверка документа перед отправкой.
//!
//! Скрытые данные делятся на два вида. Следы ([`Trace`]) хранит модель, их
//! можно удалить с отменой. Остальное ([`rest`]) лежит в файле, программа
//! только сообщает о нём.

mod pdf;
mod rest;
mod sheets;
mod slides;
mod source;
mod trace;
mod writer;

use ro_documents::OpenDocument;
use ro_i18n::{Language, Localize, Phrase};
use ro_properties::{Properties, Property};
use ro_session::{MergeKey, Model, Session, Transaction};

pub use rest::{Rest, rest};
pub use trace::{Finding, Trace};

/// Название операции для истории.
pub const CLEANING: Phrase = Phrase::new("Удаление скрытых данных", "Remove hidden data");
const PROPERTIES: Phrase = Phrase::new("Свойства документа", "Document properties");

/// Одно число статистики.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Count {
    /// Имя в ответах CLI и MCP.
    pub id: &'static str,
    pub name: Phrase,
    pub value: usize,
}

const fn count(id: &'static str, name: Phrase, value: usize) -> Count {
    Count { id, name, value }
}

/// Что проверка умеет делать с моделью редактора.
pub trait Inspected: Model {
    fn statistics(&self) -> Vec<Count>;

    /// Сколько следов этого вида в документе.
    fn traces(&self, trace: Trace) -> usize;

    /// Правка, которая убирает все следы одного вида.
    fn removal(&self, trace: Trace) -> Result<Transaction<Self>, Self::Error>;

    /// Свойства, которые можно изменить. У исходника их нет.
    fn editable(&self) -> &'static [Property] {
        &[]
    }

    fn properties(&self) -> Option<&Properties> {
        None
    }

    fn set_properties(&self, _: Properties) -> Vec<Self::Operation> {
        Vec::new()
    }

    /// Правка свойств. Без изменений операций в ней нет.
    fn describe(&self, properties: Properties) -> Transaction<Self> {
        let is_same = self.properties() == Some(&properties);
        let operations = match is_same {
            true => Vec::new(),
            false => self.set_properties(properties),
        };
        Transaction::new(PROPERTIES, operations)
    }

    fn findings(&self) -> Vec<Finding> {
        let all = Trace::ALL.iter().map(|trace| Finding {
            trace: *trace,
            count: self.traces(*trace),
        });
        all.filter(|finding| finding.count > 0).collect()
    }
}

/// Выполняет выражение для сеанса любого редактора.
macro_rules! each {
    ($document:expr, $session:ident => $body:expr) => {
        match $document {
            OpenDocument::Writer(opened) => {
                let $session = &opened.session;
                $body
            }
            OpenDocument::Sheets(opened) => {
                let $session = &opened.session;
                $body
            }
            OpenDocument::Slides(opened) => {
                let $session = &opened.session;
                $body
            }
            OpenDocument::Markdown(opened) | OpenDocument::Latex(opened) => {
                let $session = &opened.session;
                $body
            }
            OpenDocument::Pdf(opened) => {
                let $session = &opened.session;
                $body
            }
        }
    };
    (mut $document:expr, $session:ident => $body:expr) => {
        match $document {
            OpenDocument::Writer(opened) => {
                // Примечания и исправления относятся ко всему документу.
                ro_writer::close_band(&mut opened.session);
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

pub fn statistics(document: &OpenDocument) -> Vec<Count> {
    each!(document, session => session.model().statistics())
}

pub fn findings(document: &OpenDocument) -> Vec<Finding> {
    each!(document, session => session.model().findings())
}

pub fn properties(document: &OpenDocument) -> Option<&Properties> {
    each!(document, session => session.model().properties())
}

pub fn editable(document: &OpenDocument) -> &'static [Property] {
    each!(document, session => session.model().editable())
}

/// Меняет свойства одним шагом отмены. Возвращает, изменилось ли что-нибудь.
pub fn describe(
    document: &mut OpenDocument,
    properties: Properties,
    language: Language,
) -> Result<bool, String> {
    each!(mut document, session => {
        let edit = session.model().describe(properties);
        let is_edit = !edit.operations.is_empty();
        if is_edit {
            session.commit(edit).map_err(|error| error.localize(language))?;
        }
        Ok(is_edit)
    })
}

/// Удаляет следы выбранных видов одним шагом отмены. При ошибке документ
/// остаётся прежним.
pub fn clean(
    document: &mut OpenDocument,
    traces: &[Trace],
    language: Language,
) -> Result<bool, String> {
    each!(mut document, session => {
        clean_session(session, traces).map_err(|error| error.localize(language))
    })
}

fn clean_session<M: Inspected>(
    session: &mut Session<M>,
    traces: &[Trace],
) -> Result<bool, M::Error> {
    let mut trial = session.clone();
    // У каждого удаления свой ключ: два подряд отменяются порознь.
    let key = MergeKey(u64::MAX / 8 + session.revision().value());
    let mut is_changed = false;
    for trace in Trace::ALL.iter().filter(|trace| traces.contains(trace)) {
        let edit = trial.model().removal(*trace)?;
        if !edit.operations.is_empty() {
            let edit = Transaction {
                label: CLEANING,
                ..edit
            };
            trial.commit_merging(edit, key)?;
            is_changed = true;
        }
    }
    if is_changed {
        *session = trial;
    }
    Ok(is_changed)
}

#[cfg(test)]
mod tests {
    use ro_documents::{DocumentKind, OpenOptions};

    use super::*;

    #[test]
    fn hidden_data_leaves_in_one_step() {
        let options = OpenOptions::default();
        let mut document = OpenDocument::blank(DocumentKind::Slides, &options).unwrap();
        let mut known = Properties::default();
        known.set(Property::Author, "Анна");
        assert!(describe(&mut document, known, Language::Russian).unwrap());
        let OpenDocument::Slides(opened) = &mut document else {
            unreachable!()
        };
        let slide = opened.session.model().slides[0].id;
        let notes = opened.session.model().set_notes(slide, "секрет").unwrap();
        opened.session.commit(notes).unwrap();
        let before = findings(&document);
        assert!(before.iter().any(|one| one.trace == Trace::Notes));
        let traces = [Trace::Properties, Trace::Notes];
        assert!(clean(&mut document, &traces, Language::Russian).unwrap());
        let left = findings(&document);
        assert!(!left.iter().any(|one| traces.contains(&one.trace)));
        document.undo();
        assert_eq!(findings(&document), before);
    }
}
