use std::sync::Arc;

use super::Evaluator;
use crate::functions;
use crate::syntax::Expr;
use crate::value::{ErrorKind, Value};

/// Функция как значение.
#[derive(Debug, Clone)]
pub enum Lambda {
    Custom {
        parameters: Vec<Parameter>,
        body: Arc<Expr>,
        /// Переменные, видимые в месте определения.
        scope: Option<Arc<Scope>>,
    },
    /// Встроенная функция, переданная по имени: `BYROW(A1:C3,SUM)`.
    Builtin(&'static str),
}

impl PartialEq for Lambda {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Builtin(a), Self::Builtin(b)) => a == b,
            (Self::Custom { body: a, .. }, Self::Custom { body: b, .. }) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parameter {
    pub(crate) name: String,
    pub(crate) optional: bool,
}

/// Связанное имя LET или LAMBDA. Список неизменяемый, поэтому захват дешёв.
#[derive(Debug)]
pub struct Scope {
    pub(crate) name: String,
    pub(crate) value: Value,
    pub(crate) parent: Option<Arc<Scope>>,
}

impl Drop for Scope {
    /// Глубокая рекурсия строит длинную цепочку. Разбираем её циклом,
    /// иначе освобождение памяти само переполнит стек.
    fn drop(&mut self) {
        let mut next = self.parent.take();
        while let Some(scope) = next {
            match Arc::try_unwrap(scope) {
                Ok(mut scope) => next = scope.parent.take(),
                Err(_) => break,
            }
        }
    }
}

impl Evaluator<'_> {
    pub(super) fn local(&self, name: &str) -> Option<Value> {
        let mut scope = self.scope.as_ref();
        while let Some(current) = scope {
            if current.name.eq_ignore_ascii_case(name)
                || current.name.to_lowercase() == name.to_lowercase()
            {
                return Some(current.value.clone());
            }
            scope = current.parent.as_ref();
        }
        None
    }

    fn bind(&mut self, name: &str, value: Value) {
        self.scope = Some(Arc::new(Scope {
            name: name.to_owned(),
            value,
            parent: self.scope.take(),
        }));
    }

    pub(super) fn let_form(&mut self, arguments: &[Expr]) -> Value {
        if arguments.len() < 3 || arguments.len().is_multiple_of(2) {
            return Value::Error(ErrorKind::Value);
        }
        let saved = self.scope.clone();
        for pair in arguments[..arguments.len() - 1].chunks(2) {
            let Expr::Name { name, .. } = &pair[0] else {
                self.scope = saved;
                return Value::Error(ErrorKind::Name);
            };
            let value = self.eval(&pair[1]);
            self.bind(name, value);
        }
        let result = self.eval(&arguments[arguments.len() - 1]);
        self.scope = saved;
        result
    }

    pub(super) fn lambda_form(&mut self, arguments: &[Expr]) -> Value {
        let Some((body, names)) = arguments.split_last() else {
            return Value::Error(ErrorKind::Value);
        };
        let mut parameters = Vec::with_capacity(names.len());
        for name in names {
            let parameter = match name {
                Expr::Name { name, sheets: None } => Parameter {
                    name: name.clone(),
                    optional: false,
                },
                Expr::Structured(reference)
                    if reference.table.is_none() && reference.items.is_empty() =>
                {
                    match &reference.columns {
                        Some((name, None)) => Parameter {
                            name: name.clone(),
                            optional: true,
                        },
                        _ => return Value::Error(ErrorKind::Value),
                    }
                }
                _ => return Value::Error(ErrorKind::Value),
            };
            parameters.push(parameter);
        }
        Value::Lambda(Arc::new(Lambda::Custom {
            parameters,
            body: Arc::new(body.clone()),
            scope: self.scope.clone(),
        }))
    }

    pub(crate) fn invoke(&mut self, callee: &Value, mut arguments: Vec<Value>) -> Value {
        let Value::Lambda(lambda) = callee else {
            return match callee {
                Value::Error(kind) => Value::Error(*kind),
                _ => Value::Error(ErrorKind::Ref),
            };
        };
        match lambda.as_ref() {
            Lambda::Builtin(name) => match functions::find(name) {
                Some(spec) => {
                    for (index, argument) in arguments.iter_mut().enumerate() {
                        if spec.class(index) == functions::Class::Scalar {
                            *argument = self.dereference(std::mem::take(argument));
                        }
                    }
                    self.apply(spec, arguments)
                }
                None => self.unsupported(name),
            },
            Lambda::Custom {
                parameters,
                body,
                scope,
            } => {
                let required = parameters.iter().filter(|p| !p.optional).count();
                if arguments.len() > parameters.len() || arguments.len() < required {
                    return Value::Error(ErrorKind::Value);
                }
                let saved = std::mem::replace(&mut self.scope, scope.clone());
                let keeps = std::mem::replace(&mut self.keeps_rich, true);
                let mut values = arguments.into_iter();
                for parameter in parameters {
                    self.bind(&parameter.name, values.next().unwrap_or(Value::Missing));
                }
                let result = self.eval(body);
                self.keeps_rich = keeps;
                self.scope = saved;
                result
            }
        }
    }
}
