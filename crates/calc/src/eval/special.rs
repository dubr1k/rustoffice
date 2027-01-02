use super::Evaluator;
use crate::coerce;
use crate::syntax::Expr;
use crate::value::{Array, ErrorKind, Value};

/// Функции, которые сами решают, какие аргументы вычислять.
impl Evaluator<'_> {
    pub(super) fn special(&mut self, name: &str, arguments: &[Expr]) -> Option<Value> {
        Some(match name {
            "IF" => self.if_form(arguments),
            "IFS" => self.ifs_form(arguments),
            "SWITCH" => self.switch_form(arguments),
            "CHOOSE" => self.choose_form(arguments),
            "IFERROR" => self.if_error(arguments, |_| true),
            "IFNA" => self.if_error(arguments, |kind| kind == ErrorKind::Na),
            "LET" => self.let_form(arguments),
            "LAMBDA" => self.lambda_form(arguments),
            _ if name.starts_with("CUBE") => self.cube(name, arguments),
            _ => return None,
        })
    }

    fn optional(&mut self, arguments: &[Expr], index: usize, missing: Value) -> Value {
        match arguments.get(index) {
            None => missing,
            // Пропущенная ветвь `IF(a,,b)` даёт ноль.
            Some(Expr::Missing) => Value::Number(0.0),
            Some(expr) => self.eval(expr),
        }
    }

    fn if_form(&mut self, arguments: &[Expr]) -> Value {
        if !(1..=3).contains(&arguments.len()) {
            return Value::Error(ErrorKind::Value);
        }
        let condition = self.condition(&arguments[0]);
        let language = self.language();
        let Value::Array(tests) = &condition else {
            return match coerce::to_bool(&condition, language) {
                Ok(true) => self.optional(arguments, 1, Value::Bool(true)),
                Ok(false) => self.optional(arguments, 2, Value::Bool(false)),
                Err(kind) => Value::Error(kind),
            };
        };
        // IF({1,0},B:B,A:A) переставляет столбцы и в обычной формуле.
        let [on_true, on_false] = [(1, true), (2, false)].map(|(at, missing)| {
            self.in_array_mode(|own| {
                let value = own.optional(arguments, at, Value::Bool(missing));
                own.dereference(value)
            })
        });
        let (mut rows, mut columns) = (tests.rows(), tests.columns());
        for branch in [&on_true, &on_false] {
            if let Value::Array(array) = branch {
                rows = rows.max(array.rows());
                columns = columns.max(array.columns());
            }
        }
        let pick = |value: &Value, row, column| match value {
            Value::Array(array) => array
                .broadcast(row, column)
                .cloned()
                .unwrap_or(Value::Error(ErrorKind::Na)),
            scalar => scalar.clone(),
        };
        Value::array(Array::from_fn(
            rows,
            columns,
            |row, column| match coerce::to_bool(&pick(&condition, row, column), language) {
                Ok(true) => pick(&on_true, row, column),
                Ok(false) => pick(&on_false, row, column),
                Err(kind) => Value::Error(kind),
            },
        ))
    }

    fn ifs_form(&mut self, arguments: &[Expr]) -> Value {
        if arguments.is_empty() || !arguments.len().is_multiple_of(2) {
            return Value::Error(ErrorKind::Na);
        }
        let language = self.language();
        for (index, pair) in arguments.chunks(2).enumerate() {
            let condition = self.eval(&pair[0]);
            let condition = self.dereference(condition);
            if matches!(condition, Value::Array(_)) {
                return self.ifs_array(condition, &pair[1], &arguments[(index + 1) * 2..]);
            }
            match coerce::to_bool(&condition, language) {
                Ok(true) => return self.eval(&pair[1]),
                Ok(false) => {}
                Err(kind) => return Value::Error(kind),
            }
        }
        Value::Error(ErrorKind::Na)
    }

    /// Условие-массив раскладывается во вложенный выбор по элементам.
    fn ifs_array(&mut self, condition: Value, then: &Expr, rest: &[Expr]) -> Value {
        let language = self.language();
        let on_true = self.eval(then);
        let on_true = self.dereference(on_true);
        let on_false = if rest.is_empty() {
            Value::Error(ErrorKind::Na)
        } else {
            let value = self.ifs_form(rest);
            self.dereference(value)
        };
        let size = |value: &Value| match value {
            Value::Array(array) => (array.rows(), array.columns()),
            _ => (1, 1),
        };
        let sizes = [size(&condition), size(&on_true), size(&on_false)];
        let rows = sizes.iter().map(|s| s.0).max().unwrap_or(1);
        let columns = sizes.iter().map(|s| s.1).max().unwrap_or(1);
        let pick = |value: &Value, row, column| match value {
            Value::Array(array) => array
                .broadcast(row, column)
                .cloned()
                .unwrap_or(Value::Error(ErrorKind::Na)),
            scalar => scalar.clone(),
        };
        Value::array(Array::from_fn(
            rows,
            columns,
            |row, column| match coerce::to_bool(&pick(&condition, row, column), language) {
                Ok(true) => pick(&on_true, row, column),
                Ok(false) => pick(&on_false, row, column),
                Err(kind) => Value::Error(kind),
            },
        ))
    }

    fn switch_form(&mut self, arguments: &[Expr]) -> Value {
        let Some((subject, rest)) = arguments.split_first() else {
            return Value::Error(ErrorKind::Value);
        };
        let subject = self.eval(subject);
        let subject = self.dereference(subject);
        if let Value::Array(array) = &subject {
            let (rows, columns) = (array.rows(), array.columns());
            let cells = array.cells().to_vec();
            let cells = cells
                .into_iter()
                .map(|cell| {
                    let value = self.switch_value(&cell, rest);
                    let value = self.dereference(value);
                    self.first_cell(value)
                })
                .collect();
            return Value::array(Array::new(rows, columns, cells));
        }
        self.switch_value(&subject, rest)
    }

    fn switch_value(&mut self, subject: &Value, rest: &[Expr]) -> Value {
        if let Value::Error(kind) = subject {
            return Value::Error(*kind);
        }
        let (pairs, default) = rest.as_chunks::<2>();
        for [candidate, result] in pairs {
            let candidate = self.eval(candidate);
            let candidate = self.dereference(candidate);
            if let Value::Error(kind) = candidate {
                return Value::Error(kind);
            }
            if coerce::compare(subject, &candidate).is_eq() {
                return self.eval(result);
            }
        }
        match default {
            [default] => self.eval(default),
            _ => Value::Error(ErrorKind::Na),
        }
    }

    fn choose_form(&mut self, arguments: &[Expr]) -> Value {
        let Some((index, choices)) = arguments.split_first() else {
            return Value::Error(ErrorKind::Value);
        };
        let language = self.language();
        let index = self.eval(index);
        let index = self.dereference(index);
        let locate = |value: &Value| -> Result<usize, ErrorKind> {
            let number = coerce::to_number(value, language)?.trunc();
            if number >= 1.0 && number <= choices.len() as f64 {
                Ok(number as usize - 1)
            } else {
                Err(ErrorKind::Value)
            }
        };
        let Value::Array(indexes) = &index else {
            return match locate(&index) {
                Ok(index) => self.optional(choices, index, Value::Blank),
                Err(kind) => Value::Error(kind),
            };
        };
        // CHOOSE({1,2},A1:A3,B1:B3) собирает новый массив из столбцов.
        let mut values: Vec<Option<Value>> = vec![None; choices.len()];
        let (mut rows, mut columns) = (indexes.rows(), indexes.columns());
        for cell in indexes.cells() {
            if let Ok(at) = locate(cell)
                && values[at].is_none()
            {
                let value = self.in_array_mode(|own| {
                    let value = own.optional(choices, at, Value::Blank);
                    own.dereference(value)
                });
                if let Value::Array(array) = &value {
                    rows = rows.max(array.rows());
                    columns = columns.max(array.columns());
                }
                values[at] = Some(value);
            }
        }
        Value::array(Array::from_fn(rows, columns, |row, column| {
            let Some(selector) = indexes.broadcast(row, column) else {
                return Value::Error(ErrorKind::Na);
            };
            match locate(selector) {
                Ok(at) => match &values[at] {
                    Some(Value::Array(array)) => array
                        .broadcast(row, column)
                        .cloned()
                        .unwrap_or(Value::Error(ErrorKind::Na)),
                    Some(value) => value.clone(),
                    None => Value::Error(ErrorKind::Na),
                },
                Err(kind) => Value::Error(kind),
            }
        }))
    }

    fn if_error(&mut self, arguments: &[Expr], caught: impl Fn(ErrorKind) -> bool) -> Value {
        if !(1..=2).contains(&arguments.len()) {
            return Value::Error(ErrorKind::Value);
        }
        let known = self.unsupported.clone();
        // В обычной формуле столбец целиком даёт здесь одну свою ячейку, даже
        // внутри функции массива: так посчитала книга, сохранённая Excel.
        let value = self.as_ordinary(|own| own.eval(&arguments[0]));
        let value = self.dereference(value);
        if self.unsupported != known {
            // Неподдержанная функция — не ошибка данных, её нельзя скрыть.
            return value;
        }
        match &value {
            Value::Error(kind) if caught(*kind) => self.optional(arguments, 1, Value::Number(0.0)),
            Value::Array(array) if array.cells().iter().any(Value::is_error) => {
                let fallback = self.optional(arguments, 1, Value::Number(0.0));
                let fallback = self.dereference(fallback);
                Value::array(Array::from_fn(
                    array.rows(),
                    array.columns(),
                    |row, column| match array.get(row, column) {
                        Value::Error(kind) if caught(*kind) => match &fallback {
                            Value::Array(other) => other
                                .broadcast(row, column)
                                .cloned()
                                .unwrap_or(Value::Error(ErrorKind::Na)),
                            scalar => scalar.clone(),
                        },
                        cell => cell.clone(),
                    },
                ))
            }
            // Пустая ячейка остаётся пустой: в арифметике это ноль.
            _ => value,
        }
    }
}
