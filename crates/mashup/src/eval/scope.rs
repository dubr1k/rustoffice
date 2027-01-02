use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};

use super::Eval;
use crate::fault::Fault;
use crate::syntax::Bindings;
use crate::value::{Cell, Value};

/// Цепочка областей видимости.
#[derive(Clone, Default)]
pub struct Env(Option<Arc<Scope>>);

pub(crate) struct Scope {
    parent: Env,
    content: Content,
}

enum Content {
    /// Параметры функции.
    Ready(Vec<(Arc<str>, Value)>),
    /// Шаги `let`, поля записи и запросы. Вычисляются при обращении.
    Lazy(Bindings, Mutex<Vec<State>>),
}

#[derive(Clone)]
enum State {
    Pending,
    Running,
    Done(Cell),
}

impl fmt::Debug for Env {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Env")
    }
}

impl Env {
    pub(super) fn with_values(&self, values: Vec<(Arc<str>, Value)>) -> Self {
        Self(Some(Arc::new(Scope {
            parent: self.clone(),
            content: Content::Ready(values),
        })))
    }

    pub(crate) fn with_bindings(&self, bindings: Bindings) -> Self {
        let states = vec![State::Pending; bindings.len()];
        Self(Some(Arc::new(Scope {
            parent: self.clone(),
            content: Content::Lazy(bindings, Mutex::new(states)),
        })))
    }

    pub(super) fn find(&self, name: &str, eval: &mut Eval<'_>) -> Option<Cell> {
        let mut env = self;
        while let Some(scope) = &env.0 {
            match &scope.content {
                Content::Ready(values) => {
                    if let Some((_, value)) = values.iter().find(|(own, _)| &**own == name) {
                        return Some(Ok(value.clone()));
                    }
                }
                Content::Lazy(bindings, _) => {
                    if let Some(at) = bindings.iter().position(|(own, _)| &**own == name) {
                        return Some(env.force(at, eval));
                    }
                }
            }
            env = &scope.parent;
        }
        None
    }

    /// Вычисляет привязку по номеру один раз и запоминает ответ.
    pub(crate) fn force(&self, at: usize, eval: &mut Eval<'_>) -> Cell {
        let Some(scope) = &self.0 else {
            return Ok(Value::Null);
        };
        let Content::Lazy(bindings, states) = &scope.content else {
            return Ok(Value::Null);
        };
        let lock = || states.lock().unwrap_or_else(PoisonError::into_inner);
        let released = || Fault::stop("расчёт уже завершён", "the evaluation has ended");
        let state = match lock().get_mut(at) {
            Some(state) => std::mem::replace(state, State::Running),
            None => return Err(released()),
        };
        let cell = match state {
            State::Pending => {
                let cell = eval.eval(&bindings[at].1, self);
                // Функция хранит свою область, поэтому область и функция держат
                // друг друга. Такие области движок освобождает в конце.
                if matches!(
                    cell,
                    Ok(Value::Function(_) | Value::Record(_) | Value::List(_))
                ) {
                    eval.keep(Arc::downgrade(scope));
                }
                cell
            }
            State::Running => Err(Fault::expression(
                format!("{} ссылается само на себя", bindings[at].0),
                format!(
                    "a cyclic reference was encountered while evaluating {}",
                    bindings[at].0
                ),
            )),
            State::Done(cell) => cell,
        };
        if let Some(state) = lock().get_mut(at) {
            *state = State::Done(cell.clone());
        }
        cell
    }

    /// Привязка вычислена и закончилась этой ошибкой.
    pub(crate) fn failed(&self, at: usize, fault: &Fault) -> bool {
        let Some(Content::Lazy(_, states)) = self.0.as_ref().map(|scope| &scope.content) else {
            return false;
        };
        let states = states.lock().unwrap_or_else(PoisonError::into_inner);
        matches!(states.get(at), Some(State::Done(Err(own))) if own == fault)
    }
}

impl Scope {
    pub(super) fn release(&self) {
        if let Content::Lazy(_, states) = &self.content {
            // Ответы удаляются уже без блокировки: их удаление может дойти до
            // этой же области.
            let states =
                std::mem::take(&mut *states.lock().unwrap_or_else(PoisonError::into_inner));
            drop(states);
        }
    }
}
