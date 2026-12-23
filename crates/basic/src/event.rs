//! События документа и форм, на которые отвечает код.

use std::rc::Rc;

use crate::value::{Foreign, Value};

/// Событие объекта. Обработчик ищется по имени: `Worksheet_Change`.
#[derive(Debug, Clone)]
pub struct Event {
    /// Форма или объект документа, в модуле которого стоит обработчик.
    pub owner: Rc<dyn Foreign>,
    /// Начало имени обработчика строчными буквами: `textbox1`, `worksheet`.
    pub prefix: String,
    /// Объект, который могут слушать переменные `WithEvents`.
    pub source: Rc<dyn Foreign>,
    /// Имя события строчными буквами: `change`.
    pub name: &'static str,
    pub given: Vec<Value>,
}

/// Что случилось, пока работал код.
#[derive(Debug, Clone)]
pub enum News {
    Event(Event),
    /// Пользователь закрывает форму.
    Closing(Rc<dyn Foreign>),
}
