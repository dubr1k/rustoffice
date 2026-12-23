//! Учёт памяти и разбор вложенных значений без рекурсии.
//!
//! Счётчик свой у каждого потока. Исполнитель целиком живёт в одном потоке, а
//! значения между потоками не передаются, поэтому счёт всегда сходится.

use std::cell::{Cell, RefCell};

use super::Value;

thread_local! {
    static USED: Cell<usize> = const { Cell::new(0) };
    static TRASH: RefCell<Vec<Value>> = const { RefCell::new(Vec::new()) };
    static IS_BUSY: Cell<bool> = const { Cell::new(false) };
}

/// Занятый объём. Освобождается вместе с владельцем.
#[derive(Debug)]
pub(crate) struct Charge(usize);

impl Charge {
    pub(crate) fn new(size: usize) -> Self {
        USED.with(|own| own.set(own.get().saturating_add(size)));
        Self(size)
    }

    pub(crate) fn resize(&mut self, size: usize) {
        *self = Self::new(size);
    }
}

impl Drop for Charge {
    fn drop(&mut self) {
        // При завершении потока счётчика уже может не быть.
        let _ = USED.try_with(|own| own.set(own.get().saturating_sub(self.0)));
    }
}

/// Сколько байт занимают значения этого потока.
pub(crate) fn used() -> usize {
    USED.with(Cell::get)
}

/// Освобождает содержимое по очереди. Обычный `Drop` ушёл бы в рекурсию и на
/// длинной цепочке объектов исчерпал бы стек.
pub(crate) fn discard(values: impl Iterator<Item = Value>) {
    let is_nested =
        |own: &Value| matches!(own, Value::Object(_) | Value::Array(_) | Value::Record(_));
    let pushed = TRASH.try_with(|trash| {
        for value in values {
            if is_nested(&value) {
                trash.borrow_mut().push(value);
            }
        }
    });
    if pushed.is_err() || IS_BUSY.try_with(|own| own.replace(true)).unwrap_or(true) {
        return;
    }
    while let Some(value) = TRASH.with(|trash| trash.borrow_mut().pop()) {
        drop(value);
    }
    IS_BUSY.with(|own| own.set(false));
}
