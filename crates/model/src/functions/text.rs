use ro_calc::format::FormatCode;

use super::{ANY, Arguments, Function, logical, number, plain};
use crate::eval::{Eval, Node, Out};
use crate::fault::Fault;
use crate::scalar::Scalar;

macro_rules! map {
    ($name:literal, $change:expr) => {
        plain($name, 1, 1, |eval, a| {
            let change: fn(&str) -> String = $change;
            let value = a.value(0, eval)?;
            if value.is_blank() {
                return super::blank();
            }
            Ok(Scalar::text(change(&value.string())).into())
        })
    };
}

pub(super) static TABLE: &[Function] = &[
    plain("COMBINEVALUES", 3, ANY, |eval, a| {
        let separator = a.name(0, eval)?;
        let mut parts = Vec::new();
        for at in 1..a.len() {
            parts.push(a.name(at, eval)?);
        }
        Ok(Scalar::text(parts.join(&separator)).into())
    }),
    plain("CONCATENATE", 2, 2, |eval, a| {
        let text = a.name(0, eval)? + &a.name(1, eval)?;
        Ok(Scalar::text(text).into())
    }),
    plain("CONTAINSSTRING", 2, 2, |eval, a| {
        let (text, part) = (
            a.name(0, eval)?.to_lowercase(),
            a.name(1, eval)?.to_lowercase(),
        );
        logical(wild_find(&text, &part, 0).is_some())
    }),
    plain("CONTAINSSTRINGEXACT", 2, 2, |eval, a| {
        let (text, part) = (a.name(0, eval)?, a.name(1, eval)?);
        logical(text.contains(&part))
    }),
    plain("EXACT", 2, 2, |eval, a| {
        logical(a.name(0, eval)? == a.name(1, eval)?)
    }),
    plain("FIND", 2, 4, |eval, a| position(eval, a, true)),
    plain("FIXED", 1, 3, |eval, a| {
        let value = a.number_or(0, eval, 0.0)?;
        let digits = a.number_or(1, eval, 2.0)?.clamp(0.0, 127.0) as usize;
        let plain = a.value(2, eval)?.logical()?;
        let zeros = "0".repeat(digits);
        let whole = if plain { "0" } else { "#,##0" };
        let code = if digits > 0 {
            format!("{whole}.{zeros}")
        } else {
            whole.to_owned()
        };
        Ok(Scalar::text(shown(eval, &Scalar::Number(value), &code)?).into())
    }),
    plain("FORMAT", 2, 3, |eval, a| {
        let value = a.value(0, eval)?;
        let code = a.name(1, eval)?;
        if value.is_blank() {
            return Ok(Scalar::text("").into());
        }
        Ok(Scalar::text(shown(eval, &value, &code)?).into())
    }),
    plain("LEFT", 1, 2, |eval, a| {
        let count = a.number_or(1, eval, 1.0)?.max(0.0) as usize;
        let text = a.name(0, eval)?;
        Ok(Scalar::text(text.chars().take(count).collect::<String>()).into())
    }),
    plain("LEN", 1, 1, |eval, a| {
        number(a.name(0, eval)?.encode_utf16().count() as f64)
    }),
    map!("LOWER", str::to_lowercase),
    plain("MID", 3, 3, |eval, a| {
        let text = a.name(0, eval)?;
        let start = a.number_or(1, eval, 1.0)?;
        let count = a.number_or(2, eval, 0.0)?;
        if start < 1.0 || count < 0.0 {
            return Err(Fault::new(
                "MID: позиция начинается с единицы",
                "MID: the position starts at one",
            ));
        }
        let part = text.chars().skip(start as usize - 1).take(count as usize);
        Ok(Scalar::text(part.collect::<String>()).into())
    }),
    plain("REPLACE", 4, 4, |eval, a| {
        let text: Vec<char> = a.name(0, eval)?.chars().collect();
        let start = (a.number_or(1, eval, 1.0)?.max(1.0) as usize - 1).min(text.len());
        let count = a.number_or(2, eval, 0.0)?.max(0.0) as usize;
        let end = start.saturating_add(count).min(text.len());
        let mut output: String = text[..start].iter().collect();
        output.push_str(&a.name(3, eval)?);
        output.extend(&text[end..]);
        Ok(Scalar::text(output).into())
    }),
    plain("REPT", 2, 2, |eval, a| {
        let text = a.name(0, eval)?;
        let count = a.number_or(1, eval, 0.0)?.max(0.0) as usize;
        if text.len().saturating_mul(count) > 1 << 20 {
            return Err(Fault::new("текст слишком длинный", "the text is too long"));
        }
        Ok(Scalar::text(text.repeat(count)).into())
    }),
    plain("RIGHT", 1, 2, |eval, a| {
        let count = a.number_or(1, eval, 1.0)?.max(0.0) as usize;
        let text = a.name(0, eval)?;
        let skip = text.chars().count().saturating_sub(count);
        Ok(Scalar::text(text.chars().skip(skip).collect::<String>()).into())
    }),
    plain("SEARCH", 2, 4, |eval, a| position(eval, a, false)),
    plain("SUBSTITUTE", 3, 4, |eval, a| {
        let text = a.name(0, eval)?;
        let (old, new) = (a.name(1, eval)?, a.name(2, eval)?);
        if old.is_empty() {
            return Ok(Scalar::text(text).into());
        }
        let Some(which) = a.number(3, eval)? else {
            return Ok(Scalar::text(text.replace(&old, &new)).into());
        };
        let found = text
            .match_indices(&old)
            .nth((which as usize).saturating_sub(1));
        Ok(Scalar::text(match found {
            Some((at, _)) => format!("{}{new}{}", &text[..at], &text[at + old.len()..]),
            None => text,
        })
        .into())
    }),
    map!("TRIM", |text| {
        text.split(' ')
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    }),
    plain("UNICHAR", 1, 1, |eval, a| {
        let code = a.number_or(0, eval, 0.0)? as u32;
        let letter = char::from_u32(code)
            .filter(|_| code > 0)
            .ok_or_else(|| Fault::new("знака с таким кодом нет", "there is no such character"))?;
        Ok(Scalar::text(letter.to_string()).into())
    }),
    plain("UNICODE", 1, 1, |eval, a| {
        match a.name(0, eval)?.chars().next() {
            Some(letter) => number(f64::from(u32::from(letter))),
            None => super::blank(),
        }
    }),
    map!("UPPER", str::to_uppercase),
    plain("VALUE", 1, 1, |eval, a| {
        let value = a.value(0, eval)?;
        Ok(value.number()?.map_or(Scalar::Blank, Scalar::Number).into())
    }),
];

/// Формат Excel или одно из имён DAX.
fn shown(eval: &Eval<'_>, value: &Scalar, code: &str) -> Result<String, Fault> {
    let language = eval.data.language;
    let named = match code.to_lowercase().as_str() {
        "general number" => "General",
        "currency" => "$#,##0.00",
        "fixed" => "0.00",
        "standard" => "#,##0.00",
        "percent" => "0.00%",
        "scientific" => "0.00E+00",
        "true/false" => "\"True\";\"True\";\"False\"",
        "yes/no" => "\"Yes\";\"Yes\";\"No\"",
        "on/off" => "\"On\";\"On\";\"Off\"",
        "general date" => "m/d/yyyy h:mm:ss AM/PM",
        "short date" => "m/d/yyyy",
        "medium date" => "dd-mmm-yy",
        "long date" => "dddd, mmmm d, yyyy",
        "short time" => "hh:mm",
        "medium time" => "hh:mm AM/PM",
        "long time" => "h:mm:ss AM/PM",
        _ => code,
    };
    if named.is_empty() {
        return Ok(value.string().to_string());
    }
    // Коды форматов DAX записаны по-английски при любом языке.
    let format = FormatCode::parse(named, ro_i18n::Language::English);
    let value = match value {
        Scalar::Number(number) | Scalar::Date(number) => ro_calc::Value::Number(*number),
        Scalar::Logical(value) => ro_calc::Value::Number(f64::from(u8::from(*value))),
        Scalar::Text(text) => ro_calc::Value::Text(text.clone()),
        Scalar::Blank => ro_calc::Value::Blank,
    };
    Ok(format.render(&value, language, false).text)
}

/// Ищет образец со знаками `*` и `?` начиная с позиции.
fn wild_find(text: &str, pattern: &str, start: usize) -> Option<usize> {
    let text: Vec<char> = text.chars().collect();
    let pattern: Vec<char> = pattern.chars().collect();
    (start..=text.len()).find(|at| wild_start(&text[*at..], &pattern))
}

fn wild_start(text: &[char], pattern: &[char]) -> bool {
    match pattern {
        [] => true,
        ['*', rest @ ..] => (0..=text.len()).any(|at| wild_start(&text[at..], rest)),
        ['?', rest @ ..] => !text.is_empty() && wild_start(&text[1..], rest),
        ['~', letter @ ('*' | '?' | '~'), rest @ ..] | [letter, rest @ ..] => {
            text.first() == Some(letter) && wild_start(&text[1..], rest)
        }
    }
}

fn position(eval: &mut Eval<'_>, a: &[Option<Node>], is_exact: bool) -> Out {
    let (mut part, mut text) = (a.name(0, eval)?, a.name(1, eval)?);
    let start = a.number_or(2, eval, 1.0)?.max(1.0) as usize - 1;
    let found = if is_exact {
        text.char_indices()
            .enumerate()
            .skip(start)
            .find(|(_, (at, _))| text[*at..].starts_with(&part))
            .map(|(at, _)| at)
    } else {
        part = part.to_lowercase();
        text = text.to_lowercase();
        wild_find(&text, &part, start)
    };
    match (found, a.node(3)) {
        (Some(at), _) => number(at as f64 + 1.0),
        (None, Some(other)) => eval.eval(other),
        (None, None) => Err(Fault::new(
            format!("текст «{part}» не найден"),
            "the search text provided to function could not be found in the given text",
        )),
    }
}
