use crate::fault::Fault;
use crate::scalar::Scalar;
use crate::syntax::Operator;

/// Левая сторона уже решает ответ `&&` и `||`.
pub(super) fn early(operator: Operator, left: &Scalar) -> Result<Option<Scalar>, Fault> {
    Ok(match operator {
        Operator::And if !left.logical()? => Some(Scalar::Logical(false)),
        Operator::Or if left.logical()? => Some(Scalar::Logical(true)),
        _ => None,
    })
}

pub(crate) fn binary(operator: Operator, left: &Scalar, right: &Scalar) -> Result<Scalar, Fault> {
    use std::cmp::Ordering::{Equal, Greater, Less};
    let ordered =
        |test: fn(std::cmp::Ordering) -> bool| Ok(Scalar::Logical(test(left.order(right)?)));
    match operator {
        Operator::Equal => Ok(Scalar::Logical(left.same(right)?)),
        Operator::NotEqual => Ok(Scalar::Logical(!left.same(right)?)),
        Operator::Identical => Ok(Scalar::Logical(left.identical(right))),
        Operator::Less => ordered(|own| own == Less),
        Operator::LessEqual => ordered(|own| matches!(own, Less | Equal)),
        Operator::Greater => ordered(|own| own == Greater),
        Operator::GreaterEqual => ordered(|own| matches!(own, Greater | Equal)),
        Operator::And | Operator::Or => Ok(Scalar::Logical(right.logical()?)),
        Operator::Join => Ok(Scalar::text(format!("{}{}", left.string(), right.string()))),
        _ => arithmetic(operator, left, right),
    }
}

/// Пустое значение в сумме равно нулю, в произведении сохраняется.
fn arithmetic(operator: Operator, left: &Scalar, right: &Scalar) -> Result<Scalar, Fault> {
    let (a, b) = (left.number()?, right.number()?);
    if a.is_none() && b.is_none() {
        return Ok(match operator {
            Operator::Divide => Scalar::Number(f64::NAN),
            Operator::Power => Scalar::Number(1.0),
            _ => Scalar::Blank,
        });
    }
    if operator == Operator::Multiply && (a.is_none() || b.is_none()) {
        return Ok(Scalar::Blank);
    }
    if operator == Operator::Divide && a.is_none() {
        return Ok(Scalar::Blank);
    }
    let (x, y) = (a.unwrap_or(0.0), b.unwrap_or(0.0));
    let number = match operator {
        Operator::Add => x + y,
        Operator::Subtract => x - y,
        Operator::Multiply => x * y,
        Operator::Divide => x / y,
        _ => x.powf(y),
    };
    // Дата со сдвигом остаётся датой, разность дат — число дней.
    let is_date = match operator {
        Operator::Add => matches!(left, Scalar::Date(_)) != matches!(right, Scalar::Date(_)),
        Operator::Subtract => matches!(left, Scalar::Date(_)) && !matches!(right, Scalar::Date(_)),
        _ => false,
    };
    Ok(if is_date {
        Scalar::Date(number)
    } else {
        Scalar::Number(number)
    })
}
