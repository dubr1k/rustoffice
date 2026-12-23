//! Объекты библиотеки форм, которые держит код.

use std::cell::RefCell;

use ro_basic::value::{Foreign, Value};

/// К чему в форме относится объект.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Place {
    Window,
    /// Элементы окна или рамки.
    Controls(Option<usize>),
    Item(usize),
    /// Страницы набора.
    Pages(usize),
    /// Вкладки набора и одна из них.
    Tabs(usize),
    Tab(usize, usize),
    /// Шрифт элемента.
    Font(usize),
}

#[derive(Debug, Clone)]
pub(super) struct Handle {
    pub pane: usize,
    pub place: Place,
    pub class: &'static str,
}

impl Foreign for Handle {
    fn class(&self) -> &str {
        self.class
    }

    fn is_same(&self, other: &dyn Foreign) -> bool {
        let other: &dyn std::any::Any = other;
        let other = other.downcast_ref::<Self>();
        other.is_some_and(|own| (own.pane, own.place) == (self.pane, self.place))
    }
}

/// `ReturnBoolean` и `ReturnInteger`: через них обработчик отвечает форме.
#[derive(Debug)]
pub(super) struct Verdict {
    class: &'static str,
    value: RefCell<Value>,
}

impl Verdict {
    pub fn cancel() -> Self {
        Self {
            class: "ReturnBoolean",
            value: RefCell::new(Value::Boolean(false)),
        }
    }

    pub fn key(code: i32) -> Self {
        Self {
            class: "ReturnInteger",
            value: RefCell::new(Value::Long(code)),
        }
    }

    pub fn get(&self) -> Value {
        self.value.borrow().clone()
    }

    pub fn set(&self, value: Value) {
        *self.value.borrow_mut() = value;
    }

    /// Число ответа. Непонятный ответ отказом не считается.
    pub fn number(&self) -> i64 {
        self.get().whole().unwrap_or_default()
    }
}

impl Foreign for Verdict {
    fn class(&self) -> &str {
        self.class
    }

    fn is_same(&self, other: &dyn Foreign) -> bool {
        let other: &dyn std::any::Any = other;
        let other = other.downcast_ref::<Self>();
        other.is_some_and(|own| std::ptr::eq(own, self))
    }
}
