//! Действия над значениями.
//!
//! Office различает числа с объявленным типом и числа внутри `Variant`: первые
//! при переполнении дают ошибку, вторые переходят в более широкий тип. Здесь
//! действует второе правило. Код, который работает в Office, от этого не
//! ломается, а слишком большое число остановит присваивание.

use super::{CENTS, Order, Text, Value, compare, like};
use crate::fault::Fault;
use crate::locale::Locale;
use crate::syntax::Binary;

/// Настройки, от которых зависит результат.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Rules {
    pub(crate) locale: Locale,
    pub(crate) order: Order,
}

/// Сила числового типа: результат берёт более сильный.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Rank {
    Whole(u8),
    Single,
    Double,
    Currency,
    Date,
}

fn rank(value: &Value) -> Rank {
    match value {
        Value::Byte(_) => Rank::Whole(0),
        Value::Empty | Value::Boolean(_) | Value::Integer(_) => Rank::Whole(1),
        Value::Long(_) => Rank::Whole(2),
        Value::Huge(_) => Rank::Whole(3),
        Value::Single(_) => Rank::Single,
        Value::Currency(_) => Rank::Currency,
        Value::Date(_) => Rank::Date,
        _ => Rank::Double,
    }
}

pub(crate) fn binary(
    kind: Binary,
    left: &Value,
    right: &Value,
    rules: Rules,
) -> Result<Value, Fault> {
    let is_null = matches!(left, Value::Null) || matches!(right, Value::Null);
    match kind {
        Binary::Join => {
            if matches!((left, right), (Value::Null, Value::Null)) {
                return Ok(Value::Null);
            }
            return join(left, right, rules.locale);
        }
        Binary::And | Binary::Or | Binary::Xor | Binary::Eqv | Binary::Imp => {
            return logic(kind, left, right, rules.locale);
        }
        _ if is_null => return Ok(Value::Null),
        Binary::Equal
        | Binary::NotEqual
        | Binary::Less
        | Binary::LessEqual
        | Binary::Greater
        | Binary::GreaterEqual => {
            let order = compare::compare(left, right, rules)?;
            return Ok(Value::Boolean(match kind {
                Binary::Equal => order.is_eq(),
                Binary::NotEqual => order.is_ne(),
                Binary::Less => order.is_lt(),
                Binary::LessEqual => order.is_le(),
                Binary::Greater => order.is_gt(),
                _ => order.is_ge(),
            }));
        }
        Binary::Like => {
            let (text, pattern) = (left.to_text(rules.locale)?, right.to_text(rules.locale)?);
            return like::like(&text, &pattern, rules.order).map(Value::Boolean);
        }
        Binary::Is => {
            let (Value::Object(one), Value::Object(two)) = (left, right) else {
                return Err(Fault::TYPE);
            };
            return Ok(Value::Boolean(one.is_same(two)));
        }
        Binary::Add => {
            // Два текста склеиваются, текст с числом складывается.
            let is_text = |own: &Value| matches!(own, Value::Text(_));
            let is_joined = (is_text(left) && matches!(right, Value::Text(_) | Value::Empty))
                || (is_text(right) && matches!(left, Value::Empty));
            if is_joined {
                return join(left, right, rules.locale);
            }
        }
        _ => {}
    }
    calculate(kind, left, right, rules.locale)
}

fn join(left: &Value, right: &Value, locale: Locale) -> Result<Value, Fault> {
    let text = |own: &Value| match own {
        Value::Null => Ok(Text::from("")),
        other => other.to_text(locale),
    };
    let (left, right) = (text(left)?, text(right)?);
    if right.is_empty() {
        return Ok(Value::Text(left));
    }
    let mut output = String::with_capacity(left.len() + right.len());
    output.push_str(&left);
    output.push_str(&right);
    Ok(Value::text(output))
}

fn calculate(kind: Binary, left: &Value, right: &Value, locale: Locale) -> Result<Value, Fault> {
    let (one, two) = (rank(left), rank(right));
    let strong = one.max(two);
    if matches!(kind, Binary::Whole | Binary::Mod) {
        let (left, right) = (left.whole_in(locale)?, right.whole_in(locale)?);
        if right == 0 {
            return Err(Fault::ZERO);
        }
        let value = match kind {
            Binary::Mod => left.checked_rem(right).unwrap_or_default(),
            _ => left.checked_div(right).ok_or(Fault::OVERFLOW)?,
        };
        return Ok(sized(value, strong));
    }
    let is_exact = matches!(kind, Binary::Add | Binary::Subtract | Binary::Multiply);
    if is_exact && matches!((one, two), (Rank::Whole(_), Rank::Whole(_))) {
        let (left, right) = (left.whole()?, right.whole()?);
        let value = match kind {
            Binary::Add => left.checked_add(right),
            Binary::Subtract => left.checked_sub(right),
            _ => left.checked_mul(right),
        };
        return match value {
            Some(value) => Ok(sized(value, strong)),
            None => finite(plain(kind, left as f64, right as f64)),
        };
    }
    // Умножение денег на дробное число даёт дробное, сложение остаётся
    // деньгами.
    let is_money = strong == Rank::Currency
        && match kind {
            Binary::Add | Binary::Subtract => true,
            Binary::Multiply => one.min(two) < Rank::Single || one == two,
            _ => false,
        };
    if is_money {
        let (left, right) = (left.to_currency(locale)?, right.to_currency(locale)?);
        let value = match kind {
            Binary::Add => left.checked_add(right),
            Binary::Subtract => left.checked_sub(right),
            _ => product(left, right),
        };
        return value.map(Value::Currency).ok_or(Fault::OVERFLOW);
    }
    let (first, second) = (left.number_in(locale)?, right.number_in(locale)?);
    if kind == Binary::Divide && second == 0.0 {
        return Err(if first == 0.0 {
            Fault::OVERFLOW
        } else {
            Fault::ZERO
        });
    }
    if kind == Binary::Power && first == 0.0 && second < 0.0 {
        return Err(Fault::ARGUMENT);
    }
    let value = plain(kind, first, second);
    if value.is_nan() {
        return Err(Fault::ARGUMENT);
    }
    let is_date = match kind {
        Binary::Add => strong == Rank::Date,
        // Разница двух дат — число дней.
        Binary::Subtract => one == Rank::Date && two != Rank::Date,
        _ => false,
    };
    if is_date {
        return match super::date::Moment::of(value) {
            Some(_) => Ok(Value::Date(value)),
            None => Err(Fault::OVERFLOW),
        };
    }
    let is_short = strong == Rank::Single && kind != Binary::Power;
    let has_long = one.min(two) >= Rank::Whole(2) && one.min(two) < Rank::Single;
    let narrow = value as f32;
    if is_short && !has_long && narrow.is_finite() {
        return Ok(Value::Single(narrow));
    }
    finite(value)
}

fn plain(kind: Binary, left: f64, right: f64) -> f64 {
    match kind {
        Binary::Add => left + right,
        Binary::Subtract => left - right,
        Binary::Multiply => left * right,
        Binary::Power => left.powf(right),
        _ => left / right,
    }
}

fn finite(value: f64) -> Result<Value, Fault> {
    let is_right = value.is_finite();
    is_right
        .then_some(Value::Double(value))
        .ok_or(Fault::OVERFLOW)
}

fn product(left: i64, right: i64) -> Option<i64> {
    let exact = i128::from(left) * i128::from(right);
    let (own, rest) = (exact / i128::from(CENTS), exact % i128::from(CENTS));
    let half = i128::from(CENTS / 2);
    i64::try_from(own + i128::from(rest >= half) - i128::from(rest <= -half)).ok()
}

/// Целое не уже исходного типа.
fn sized(value: i64, rank: Rank) -> Value {
    match rank {
        Rank::Whole(0) if u8::try_from(value).is_ok() => Value::Byte(value as u8),
        Rank::Whole(0 | 1) => Value::whole_number(value),
        Rank::Whole(3) => Value::Huge(value),
        _ => i32::try_from(value).map_or(Value::Huge(value), Value::Long),
    }
}

/// Логические действия идут по битам. Из двух логических выходит логическое.
fn logic(kind: Binary, left: &Value, right: &Value, locale: Locale) -> Result<Value, Fault> {
    let bits = |own: &Value| match own {
        Value::Null => Ok(None),
        Value::Text(_) if own.truth(locale).is_ok() && own.number_in(locale).is_err() => {
            Ok(Some(-i64::from(own.truth(locale)?)))
        }
        other => other.whole_in(locale).map(Some),
    };
    let (one, two) = (bits(left)?, bits(right)?);
    let value = match (kind, one, two) {
        (Binary::And, Some(one), Some(two)) => one & two,
        // Ложь решает исход и рядом с Null, истина — для Or.
        (Binary::And, Some(0), None) | (Binary::And, None, Some(0)) => 0,
        (Binary::Or, Some(one), Some(two)) => one | two,
        (Binary::Or, Some(own), None) | (Binary::Or, None, Some(own)) if own != 0 => own,
        (Binary::Xor, Some(one), Some(two)) => one ^ two,
        (Binary::Eqv, Some(one), Some(two)) => !(one ^ two),
        (Binary::Imp, Some(one), Some(two)) => !one | two,
        (Binary::Imp, Some(0), None) => -1,
        (Binary::Imp, None, Some(own)) if own != 0 => own,
        _ => return Ok(Value::Null),
    };
    let is_truth = |own: &Value| matches!(own, Value::Boolean(_) | Value::Null | Value::Text(_));
    if is_truth(left) && is_truth(right) {
        return Ok(Value::Boolean(value != 0));
    }
    Ok(sized(
        value,
        rank(left).max(rank(right)).min(Rank::Whole(3)),
    ))
}

pub(crate) fn not(value: &Value, locale: Locale) -> Result<Value, Fault> {
    Ok(match value {
        Value::Null => Value::Null,
        Value::Boolean(own) => Value::Boolean(!own),
        Value::Byte(own) => Value::Byte(!own),
        Value::Text(own) if own.eq_ignore_ascii_case("true") => Value::Boolean(false),
        Value::Text(own) if own.eq_ignore_ascii_case("false") => Value::Boolean(true),
        other => sized(!other.whole_in(locale)?, rank(other).min(Rank::Whole(3))),
    })
}

pub(crate) fn negate(value: &Value, locale: Locale) -> Result<Value, Fault> {
    Ok(match value {
        Value::Null => Value::Null,
        Value::Single(own) => Value::Single(-own),
        Value::Currency(own) => Value::Currency(own.checked_neg().ok_or(Fault::OVERFLOW)?),
        Value::Date(own) => Value::Date(-own),
        Value::Empty | Value::Boolean(_) | Value::Byte(_) | Value::Integer(_) => {
            Value::whole_number(-value.whole()?)
        }
        Value::Long(_) | Value::Huge(_) => {
            let own = value.whole()?.checked_neg().ok_or(Fault::OVERFLOW)?;
            sized(own, rank(value))
        }
        other => Value::Double(-other.number_in(locale)?),
    })
}

#[cfg(test)]
mod tests {
    use ro_i18n::Language;

    use super::*;

    const RULES: Rules = Rules {
        locale: Locale {
            language: Language::English,
        },
        order: Order::Binary,
    };

    fn text(kind: Binary, left: Value, right: Value) -> String {
        let own = binary(kind, &left, &right, RULES).unwrap();
        format!(
            "{} {}",
            own.type_name(),
            &*own.to_text(RULES.locale).unwrap()
        )
    }

    #[test]
    fn results_take_the_wider_type() {
        use Value::{Byte, Currency, Date, Double, Integer, Long, Single};
        assert_eq!(text(Binary::Add, Integer(1), Long(2)), "Long 3");
        assert_eq!(
            text(Binary::Multiply, Integer(200), Integer(200)),
            "Long 40000"
        );
        assert_eq!(text(Binary::Subtract, Byte(1), Byte(2)), "Integer -1");
        assert_eq!(text(Binary::Divide, Integer(1), Integer(4)), "Double 0.25");
        assert_eq!(text(Binary::Multiply, Single(1.5), Long(2)), "Double 3");
        assert_eq!(text(Binary::Add, Date(2.0), Integer(1)), "Date 1/2/1900");
        assert_eq!(
            text(Binary::Multiply, Currency(15_000), Currency(15_000)),
            "Currency 2.25"
        );
        assert_eq!(
            text(Binary::Multiply, Currency(15_000), Double(1.5)),
            "Double 2.25"
        );
        assert_eq!(text(Binary::Mod, Integer(-7), Integer(3)), "Integer -1");
        assert_eq!(text(Binary::Whole, Double(7.5), Integer(3)), "Long 2");
    }

    #[test]
    fn text_joins_or_adds() {
        let own = |text: &str| Value::from(text);
        assert_eq!(text(Binary::Add, own("1"), own("2")), "String 12");
        assert_eq!(text(Binary::Add, own("1"), Value::Integer(2)), "Double 3");
        assert_eq!(
            text(Binary::Join, Value::Integer(1), Value::Null),
            "String 1"
        );
        let wrong = binary(Binary::Add, &own("a"), &Value::Integer(1), RULES);
        assert_eq!(wrong.unwrap_err(), Fault::TYPE);
    }

    #[test]
    fn null_spreads_except_when_the_answer_is_known() {
        let own = |kind, left, right| binary(kind, &left, &right, RULES).unwrap();
        assert!(matches!(
            own(Binary::Equal, Value::Null, Value::Null),
            Value::Null
        ));
        let known = own(Binary::And, Value::Boolean(false), Value::Null);
        assert!(matches!(known, Value::Boolean(false)));
        let known = own(Binary::Or, Value::Null, Value::Boolean(true));
        assert!(matches!(known, Value::Boolean(true)));
    }
}
