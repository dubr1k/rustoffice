//! Разбор аргументов обращения к объекту.

use ro_basic::value::Value;
use ro_basic::{Fault, Given, Locale};

/// Раскладывает аргументы по местам. Пропущенные остаются `Missing`.
pub(crate) fn arranged<const N: usize>(
    given: &[Given],
    names: [&str; N],
) -> Result<[Value; N], Fault> {
    let mut output = [const { Value::Missing }; N];
    for (at, own) in given.iter().enumerate() {
        let at = match &own.name {
            Some(name) => {
                let found = names.iter().position(|known| *known == &**name);
                found.ok_or_else(|| Fault::NAMED.about(&**name))?
            }
            None => at,
        };
        *output.get_mut(at).ok_or(Fault::COUNT)? = own.value.clone();
    }
    Ok(output)
}

/// Обращение без аргументов.
pub(crate) fn nothing(given: &[Given]) -> Result<(), Fault> {
    match given.is_empty() {
        true => Ok(()),
        false => Err(Fault::COUNT),
    }
}

/// Необязательный аргумент.
pub(crate) fn given(value: &Value) -> Option<&Value> {
    (!matches!(value, Value::Missing)).then_some(value)
}

pub(crate) fn whole(value: &Value) -> Result<Option<i64>, Fault> {
    given(value).map(Value::whole).transpose()
}

pub(crate) fn number(value: &Value, locale: Locale) -> Result<Option<f64>, Fault> {
    given(value).map(|own| own.number_in(locale)).transpose()
}

pub(crate) fn truth(value: &Value, locale: Locale) -> Result<Option<bool>, Fault> {
    given(value).map(|own| own.truth(locale)).transpose()
}

pub(crate) fn text(value: &Value, locale: Locale) -> Result<Option<String>, Fault> {
    let own = given(value).map(|own| own.to_text(locale)).transpose()?;
    Ok(own.map(|own| own.to_string()))
}

/// Обязательный аргумент.
pub(crate) fn needed<T>(value: Option<T>) -> Result<T, Fault> {
    value.ok_or(Fault::OPTIONAL)
}

/// Номер элемента с единицы переводит в место с нуля.
pub(crate) fn place(value: &Value, count: usize) -> Result<usize, Fault> {
    let index = usize::try_from(value.whole()?).ok();
    let index = index.and_then(|index| index.checked_sub(1));
    index.filter(|index| *index < count).ok_or(Fault::SUBSCRIPT)
}
