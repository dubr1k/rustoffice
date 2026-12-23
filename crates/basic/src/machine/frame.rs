//! Кадр вызова.

use std::collections::HashMap;
use std::rc::Rc;

use super::place::Spot;
use crate::program::{Code, Trap};
use crate::syntax::Name;
use crate::value::{Object, Slot, Value};

pub(super) struct Frame {
    pub(super) code: Rc<Code>,
    pub(super) me: Option<Object>,
    pub(super) locals: HashMap<Name, Slot>,
    /// Скрытые места циклов, `With` и `Select`.
    pub(super) places: Vec<Hidden>,
    /// Следующий шаг.
    pub(super) at: usize,
    /// Шаг и строка, на которых кадр был последний раз.
    pub(super) seen: usize,
    pub(super) line: usize,
    pub(super) trap: Trap,
    /// Шаг с ошибкой, пока её обрабатывает код.
    pub(super) failed: Option<usize>,
    pub(super) returns: Vec<usize>,
}

pub(super) enum Hidden {
    None,
    Value(Value),
    /// Конец и шаг цикла.
    Range(Value, Value),
    Items(std::vec::IntoIter<Value>),
    With(Spot),
}

impl Frame {
    pub(super) fn new(code: Rc<Code>, me: Option<Object>, locals: HashMap<Name, Slot>) -> Self {
        let places = std::iter::repeat_with(|| Hidden::None).take(code.places);
        Self {
            places: places.collect(),
            code,
            me,
            locals,
            at: 0,
            seen: 0,
            line: 0,
            trap: Trap::Off,
            failed: None,
            returns: Vec::new(),
        }
    }
}
