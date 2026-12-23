use super::{Evaluator, MAX_ARRAY};
use crate::coerce;
use crate::syntax::{BinaryOp, Expr, UnaryOp};
use crate::value::{Array, ErrorKind, Value};

impl Evaluator<'_> {
    pub(super) fn unary(&mut self, op: UnaryOp, value: Value) -> Value {
        match op {
            // Унарный плюс не меняет даже тип значения.
            UnaryOp::Plus => value,
            UnaryOp::Minus => self.map_number(value, |number| -number),
        }
    }

    pub(super) fn percent(&mut self, value: Value) -> Value {
        self.map_number(value, |number| number / 100.0)
    }

    fn map_number(&mut self, value: Value, change: impl Fn(f64) -> f64) -> Value {
        let language = self.language();
        let one = |value: &Value| match coerce::to_number(value, language) {
            Ok(number) => Value::number(change(number)),
            Err(kind) => Value::Error(kind),
        };
        match self.dereference(value) {
            Value::Array(array) => Value::array(array.map(one)),
            scalar => one(&scalar),
        }
    }

    pub(super) fn binary(&mut self, op: BinaryOp, left: &Expr, right: &Expr) -> Value {
        let a = self.eval(left);
        let b = self.eval(right);
        match op {
            BinaryOp::Range => return self.range_between(&a, &b),
            BinaryOp::Intersection => return self.intersection(&a, &b),
            BinaryOp::Union => return self.union(&a, &b),
            _ => {}
        }
        let a = self.dereference(a);
        let b = self.dereference(b);
        self.elementwise(op, &a, &b)
    }

    fn elementwise(&mut self, op: BinaryOp, a: &Value, b: &Value) -> Value {
        let size = |value: &Value| match value {
            Value::Array(array) => (array.rows(), array.columns()),
            _ => (1, 1),
        };
        if !matches!(a, Value::Array(_)) && !matches!(b, Value::Array(_)) {
            return self.scalar(op, a, b);
        }
        let ((rows_a, columns_a), (rows_b, columns_b)) = (size(a), size(b));
        let (rows, columns) = (rows_a.max(rows_b), columns_a.max(columns_b));
        if rows * columns > MAX_ARRAY {
            return Value::Error(ErrorKind::Num);
        }
        let pick = |value: &Value, row: usize, column: usize| match value {
            Value::Array(array) => array.broadcast(row, column).cloned(),
            scalar => Some(scalar.clone()),
        };
        Value::array(Array::from_fn(rows, columns, |row, column| {
            match (pick(a, row, column), pick(b, row, column)) {
                (Some(a), Some(b)) => self.scalar(op, &a, &b),
                _ => Value::Error(ErrorKind::Na),
            }
        }))
    }

    fn scalar(&self, op: BinaryOp, a: &Value, b: &Value) -> Value {
        let language = self.language();
        if let Value::Error(kind) = a {
            return Value::Error(*kind);
        }
        if let Value::Error(kind) = b {
            return Value::Error(*kind);
        }
        if matches!(a, Value::Lambda(_)) || matches!(b, Value::Lambda(_)) {
            return Value::Error(ErrorKind::Calc);
        }
        let compared =
            |accept: fn(std::cmp::Ordering) -> bool| Value::Bool(accept(coerce::compare(a, b)));
        match op {
            BinaryOp::Equal => return compared(|order| order.is_eq()),
            BinaryOp::NotEqual => return compared(|order| order.is_ne()),
            BinaryOp::Less => return compared(|order| order.is_lt()),
            BinaryOp::LessEqual => return compared(|order| order.is_le()),
            BinaryOp::Greater => return compared(|order| order.is_gt()),
            BinaryOp::GreaterEqual => return compared(|order| order.is_ge()),
            BinaryOp::Concat => {
                return match (coerce::to_text(a, language), coerce::to_text(b, language)) {
                    (Ok(a), Ok(b)) if a.chars().count() + b.chars().count() > 32_767 => {
                        Value::Error(ErrorKind::Value)
                    }
                    (Ok(a), Ok(b)) => Value::from(format!("{a}{b}")),
                    (Err(kind), _) | (_, Err(kind)) => Value::Error(kind),
                };
            }
            _ => {}
        }
        let (a, b) = match (
            coerce::to_number(a, language),
            coerce::to_number(b, language),
        ) {
            (Ok(a), Ok(b)) => (a, b),
            (Err(kind), _) | (_, Err(kind)) => return Value::Error(kind),
        };
        match op {
            BinaryOp::Add => Value::number(a + b),
            BinaryOp::Subtract => Value::number(a - b),
            BinaryOp::Multiply => Value::number(a * b),
            BinaryOp::Divide if b == 0.0 => Value::Error(ErrorKind::Div0),
            BinaryOp::Divide => Value::number(a / b),
            BinaryOp::Power => power(a, b),
            _ => Value::Error(ErrorKind::Value),
        }
    }
}

pub(crate) fn power(base: f64, exponent: f64) -> Value {
    if base == 0.0 && exponent == 0.0 {
        return Value::Error(ErrorKind::Num);
    }
    if base == 0.0 && exponent < 0.0 {
        return Value::Error(ErrorKind::Div0);
    }
    Value::number(base.powf(exponent))
}

/// Excel обнуляет ничтожный остаток, если последняя операция — сложение или
/// вычитание: `=0.5-0.4-0.1` даёт 0.
pub(super) fn snap_to_zero(number: f64, expr: &Expr, evaluator: &mut Evaluator<'_>) -> f64 {
    let Expr::Binary(op @ (BinaryOp::Add | BinaryOp::Subtract), left, _) = expr else {
        return number;
    };
    let _ = op;
    if number == 0.0 || number.abs() > 1e-10 {
        return number;
    }
    let left = evaluator.eval(left);
    match evaluator.dereference(left) {
        Value::Number(left) if number.abs() < left.abs() * 1e-15 => 0.0,
        _ => number,
    }
}
