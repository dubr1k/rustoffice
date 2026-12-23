//! Общее устройство трёх объектных моделей.

use std::rc::Rc;

use ro_basic::value::{Foreign, Value};
use ro_basic::{Event, Fault, Given};
use ro_commands::{CommandError, Plan};
use ro_i18n::{Language, Localize, Phrase};

use crate::Occasion;

/// Объектная модель одной программы. Работает с черновиком документа.
pub(crate) trait Suite {
    /// Имя без объекта, кроме постоянных: `ActiveSheet`, `Selection`.
    fn global(&mut self, name: &str, given: &[Given]) -> Result<Option<Value>, Fault>;

    /// Объект, которому принадлежит модуль документа.
    fn module(&mut self, name: &str) -> Option<Value>;

    fn call(
        &mut self,
        object: &Rc<dyn Foreign>,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault>;

    fn set(
        &mut self,
        object: &Rc<dyn Foreign>,
        member: &str,
        given: &[Given],
        value: Value,
    ) -> Result<(), Fault>;

    fn items(&mut self, object: &Rc<dyn Foreign>) -> Result<Vec<Value>, Fault>;

    fn bracket(&mut self, text: &str) -> Result<Value, Fault>;

    /// События, которыми об этом узнаёт код. Последний аргумент события с
    /// отказом — `Cancel`.
    fn occasion(&mut self, _: &Occasion) -> Vec<Event> {
        Vec::new()
    }

    /// Событие от того, что сделал сам макрос.
    fn news(&mut self) -> Option<Event> {
        None
    }

    /// Правки одним шагом отмены. `None` — макрос ничего не менял.
    fn finish(self: Box<Self>, label: Phrase) -> Option<Plan>;
}

/// Отказ общей операции становится ошибкой 1004 с тем же объяснением.
pub(crate) fn refused(error: &CommandError, language: Language) -> Fault {
    Fault::host(error.localize(language))
}

/// Макрос просит то, чего программа не умеет. Молчать об этом нельзя: код
/// продолжил бы, будто всё удалось.
pub(crate) fn unsupported(text: Phrase, language: Language) -> Fault {
    Fault::host(text.get(language))
}

/// Свойства программы, которые ни на что не влияют: перерисовка, предупреждения.
/// Макрос может их записать и прочитать обратно.
#[derive(Debug, Default)]
pub(crate) struct Switches(Vec<(String, Value)>);

impl Switches {
    pub fn get(&self, name: &str) -> Option<Value> {
        let mut own = self.0.iter();
        own.find(|(known, _)| known == name)
            .map(|(_, value)| value.clone())
    }

    pub fn set(&mut self, name: &str, value: Value) {
        match self.0.iter_mut().find(|(known, _)| known == name) {
            Some((_, own)) => *own = value,
            None => self.0.push((name.to_owned(), value)),
        }
    }
}
