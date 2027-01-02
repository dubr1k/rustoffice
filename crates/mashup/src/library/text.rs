use std::sync::Arc;

use super::{ANY, Arguments, Row, names_of, option};
use crate::eval::Eval;
use crate::fault::Fault;
use crate::value::{Cell, Value};

pub(super) const TABLE: &[Row] = &[
    ("Character.FromNumber", 1, 1, |_, a| {
        if !a.has(0) {
            return Ok(Value::Null);
        }
        char::from_u32(a.count(0)? as u32)
            .map(|letter| Value::text(letter.to_string()))
            .ok_or_else(|| {
                Fault::expression("знака с таким кодом нет", "there is no such character")
            })
    }),
    ("Character.ToNumber", 1, 1, |_, a| {
        if !a.has(0) {
            return Ok(Value::Null);
        }
        Ok(a.text(0)?.chars().next().map_or(Value::Null, |letter| {
            Value::Number(f64::from(u32::from(letter)))
        }))
    }),
    ("Text.AfterDelimiter", 2, 3, |_, a| {
        around(a, |text, found| found.map_or("", |(_, end)| &text[end..]))
    }),
    ("Text.At", 2, 2, |_, a| {
        let at = a.count(1)?;
        a.text(0)?
            .chars()
            .nth(at)
            .map(|letter| Value::text(letter.to_string()))
            .ok_or_else(beyond)
    }),
    ("Text.BeforeDelimiter", 2, 3, |_, a| {
        around(a, |text, found| {
            found.map_or(text, |(start, _)| &text[..start])
        })
    }),
    ("Text.BetweenDelimiters", 3, 5, between),
    ("Text.Clean", 1, 1, |_, a| {
        map(a, |text| {
            text.chars().filter(|own| !own.is_control()).collect()
        })
    }),
    ("Text.Combine", 1, 2, |_, a| {
        let separator = if a.has(1) {
            a.text(1)?.clone()
        } else {
            "".into()
        };
        let mut output = String::new();
        let mut is_first = true;
        for item in a.list(0)?.iter() {
            match item.clone()? {
                Value::Null => continue,
                Value::Text(text) => {
                    if !is_first {
                        output.push_str(&separator);
                    }
                    output.push_str(&text);
                }
                other => return Err(super::wrong_type(&other, "text")),
            }
            is_first = false;
        }
        Ok(Value::text(output))
    }),
    ("Text.Contains", 2, 3, |e, a| {
        compared(e, a, |text, part| text.contains(part))
    }),
    ("Text.End", 2, 2, |_, a| {
        let count = a.count(1)?;
        map(a, |text| {
            let skip = text.chars().count().saturating_sub(count);
            text.chars().skip(skip).collect()
        })
    }),
    ("Text.EndsWith", 2, 3, |e, a| {
        compared(e, a, |text, part| text.ends_with(part))
    }),
    ("Text.Format", 2, 3, format),
    ("Text.InferNumberType", 1, 2, |e, a| {
        let culture = a.culture(1, e)?;
        let number = crate::number::parse(a.text(0)?, culture)
            .ok_or_else(|| Fault::format("это не число", "the text is not a number"))?;
        let base = if number.fract() == 0.0 {
            crate::kind::Base::Integer
        } else {
            crate::kind::Base::Number
        };
        Ok(Value::Type(crate::kind::Kind::new(base)))
    }),
    ("Text.Insert", 3, 3, |_, a| {
        let (at, part) = (a.count(1)?, a.text(2)?.clone());
        edited(a, at, 0, &part)
    }),
    ("Text.Length", 1, 1, |_, a| {
        if !a.has(0) {
            return Ok(Value::Null);
        }
        Ok(Value::Number(a.text(0)?.encode_utf16().count() as f64))
    }),
    ("Text.Lower", 1, 2, |_, a| map(a, str::to_lowercase)),
    ("Text.Middle", 2, 3, |_, a| {
        let (start, count) = (a.count(1)?, a.count_or(2, ANY)?);
        map(a, |text| text.chars().skip(start).take(count).collect())
    }),
    ("Text.NewGuid", 0, 0, |e, _| {
        let mut digits = String::new();
        for at in 0..32 {
            let digit = match at {
                12 => 4,
                16 => 8 + (e.host.random() * 4.0) as u32 % 4,
                _ => (e.host.random() * 16.0) as u32 % 16,
            };
            if matches!(at, 8 | 12 | 16 | 20) {
                digits.push('-');
            }
            digits.extend(char::from_digit(digit, 16));
        }
        Ok(Value::text(digits))
    }),
    ("Text.PadEnd", 2, 3, |_, a| {
        pad(a, |text, fill| format!("{text}{fill}"))
    }),
    ("Text.PadStart", 2, 3, |_, a| {
        pad(a, |text, fill| format!("{fill}{text}"))
    }),
    ("Text.PositionOf", 2, 4, |_, a| {
        let part = a.text(1)?.clone();
        positions(a, &[part])
    }),
    ("Text.PositionOfAny", 2, 3, |_, a| {
        let parts = a.names(1)?;
        positions(a, &parts)
    }),
    ("Text.Proper", 1, 2, |_, a| {
        map(a, |text| {
            let mut is_start = true;
            let mut output = String::with_capacity(text.len());
            for letter in text.chars() {
                if is_start {
                    output.extend(letter.to_uppercase());
                } else {
                    output.extend(letter.to_lowercase());
                }
                is_start = !(letter.is_alphanumeric() || letter == '\'');
            }
            output
        })
    }),
    ("Text.Range", 2, 3, |_, a| {
        if !a.has(0) {
            return Ok(Value::Null);
        }
        let length = a.text(0)?.chars().count();
        let start = a.count(1)?;
        let count = a.count_or(2, length.saturating_sub(start))?;
        if start > length || count > length - start {
            return Err(beyond());
        }
        map(a, |text| text.chars().skip(start).take(count).collect())
    }),
    ("Text.Remove", 2, 2, |_, a| {
        let set = letters(a.at(1))?;
        map(a, |text| {
            text.chars().filter(|own| !set.contains(own)).collect()
        })
    }),
    ("Text.RemoveRange", 2, 3, |_, a| {
        let (at, count) = (a.count(1)?, a.count_or(2, 1)?);
        edited(a, at, count, "")
    }),
    ("Text.Repeat", 2, 2, |e, a| {
        let count = a.count(1)?;
        let size = a.at(0);
        if let Value::Text(text) = size {
            e.spend(text.len().saturating_mul(count) / 64)?;
        }
        map(a, |text| text.repeat(count))
    }),
    ("Text.Replace", 3, 3, |_, a| {
        let (old, new) = (a.text(1)?.clone(), a.text(2)?.clone());
        map(a, |text| {
            if old.is_empty() {
                text.to_owned()
            } else {
                text.replace(&*old, &new)
            }
        })
    }),
    ("Text.ReplaceRange", 4, 4, |_, a| {
        let (at, count) = (a.count(1)?, a.count(2)?);
        let part = a.text(3)?.clone();
        edited(a, at, count, &part)
    }),
    ("Text.Reverse", 1, 1, |_, a| {
        map(a, |text| text.chars().rev().collect())
    }),
    ("Text.Select", 2, 2, |_, a| {
        let set = letters(a.at(1))?;
        map(a, |text| {
            text.chars().filter(|own| set.contains(own)).collect()
        })
    }),
    ("Text.Split", 2, 2, |_, a| {
        let separator = a.text(1)?;
        Ok(Value::list(if separator.is_empty() {
            vec![Value::Text(a.text(0)?.clone())]
        } else {
            a.text(0)?.split(&**separator).map(Value::text).collect()
        }))
    }),
    ("Text.SplitAny", 2, 2, |_, a| {
        let set: Vec<char> = a.text(1)?.chars().collect();
        Ok(Value::list(a.text(0)?.split(&set[..]).map(Value::text)))
    }),
    ("Text.Start", 2, 2, |_, a| {
        let count = a.count(1)?;
        map(a, |text| text.chars().take(count).collect())
    }),
    ("Text.StartsWith", 2, 3, |e, a| {
        compared(e, a, |text, part| text.starts_with(part))
    }),
    ("Text.ToList", 1, 1, |_, a| {
        Ok(Value::list(
            a.text(0)?.chars().map(|own| Value::text(own.to_string())),
        ))
    }),
    ("Text.Trim", 1, 2, |_, a| {
        let set = trim_set(a)?;
        map(a, |text| text.trim_matches(&*set).to_owned())
    }),
    ("Text.TrimEnd", 1, 2, |_, a| {
        let set = trim_set(a)?;
        map(a, |text| text.trim_end_matches(&*set).to_owned())
    }),
    ("Text.TrimStart", 1, 2, |_, a| {
        let set = trim_set(a)?;
        map(a, |text| text.trim_start_matches(&*set).to_owned())
    }),
    ("Text.Upper", 1, 2, |_, a| map(a, str::to_uppercase)),
];

fn beyond() -> Fault {
    Fault::expression(
        "позиция выходит за границы текста",
        "the position is outside the text",
    )
}

fn map(a: &[Value], change: impl FnOnce(&str) -> String) -> Cell {
    if !a.has(0) {
        return Ok(Value::Null);
    }
    Ok(Value::text(change(a.text(0)?)))
}

/// Вырезает `count` знаков с позиции и вставляет вместо них текст.
fn edited(a: &[Value], at: usize, count: usize, part: &str) -> Cell {
    if !a.has(0) {
        return Ok(Value::Null);
    }
    let letters: Vec<char> = a.text(0)?.chars().collect();
    let end = at.checked_add(count).filter(|end| *end <= letters.len());
    let end = end.ok_or_else(beyond)?;
    let mut output: String = letters[..at].iter().collect();
    output.push_str(part);
    output.extend(&letters[end..]);
    Ok(Value::text(output))
}

fn letters(value: &Value) -> Result<Vec<char>, Fault> {
    Ok(names_of(value)?
        .iter()
        .flat_map(|text| text.chars().collect::<Vec<_>>())
        .collect())
}

fn trim_set(a: &[Value]) -> Result<Box<dyn Fn(char) -> bool>, Fault> {
    if !a.has(1) {
        return Ok(Box::new(char::is_whitespace));
    }
    let set = letters(a.at(1))?;
    Ok(Box::new(move |letter| set.contains(&letter)))
}

fn pad(a: &[Value], build: impl Fn(&str, &str) -> String) -> Cell {
    let width = a.count(1)?;
    let fill = if a.has(2) {
        a.text(2)?.chars().next().unwrap_or(' ')
    } else {
        ' '
    };
    if width > 1 << 20 {
        return Err(beyond());
    }
    map(a, |text| {
        let lack = width.saturating_sub(text.chars().count());
        build(text, &fill.to_string().repeat(lack))
    })
}

/// Поиск с необязательным сравнением третьим аргументом.
fn compared(eval: &mut Eval<'_>, a: &[Value], test: impl Fn(&str, &str) -> bool) -> Cell {
    if !a.has(0) {
        return Ok(Value::Null);
    }
    let (text, part) = (a.text(0)?, a.text(1)?);
    if a.has(2) && super::criteria::ignores_case(a.at(2), eval)? {
        return Ok(Value::Logical(test(
            &text.to_lowercase(),
            &part.to_lowercase(),
        )));
    }
    Ok(Value::Logical(test(text, part)))
}

/// Разделитель по номеру: число или `{номер, RelativePosition.FromEnd}`.
fn delimiter(text: &str, sign: &str, place: &Value) -> Result<Option<(usize, usize)>, Fault> {
    let (index, from_end) = match place {
        Value::Null => (0, false),
        Value::Number(index) => (*index as usize, false),
        Value::List(items) => {
            let items = super::values_of(items)?;
            (items.count(0)?, items.number_or(1, 0.0)? != 0.0)
        }
        other => return Err(super::wrong_type(other, "number")),
    };
    if sign.is_empty() {
        return Ok(None);
    }
    let start = if from_end {
        text.rmatch_indices(sign).nth(index)
    } else {
        text.match_indices(sign).nth(index)
    };
    Ok(start.map(|(start, sign)| (start, start + sign.len())))
}

fn around(a: &[Value], cut: impl for<'t> Fn(&'t str, Option<(usize, usize)>) -> &'t str) -> Cell {
    if !a.has(0) {
        return Ok(Value::Null);
    }
    let text = a.text(0)?;
    let found = delimiter(text, a.text(1)?, a.at(2))?;
    Ok(Value::text(cut(text, found)))
}

fn between(_: &mut Eval<'_>, a: &[Value]) -> Cell {
    if !a.has(0) {
        return Ok(Value::Null);
    }
    let text = a.text(0)?;
    let Some((_, start)) = delimiter(text, a.text(1)?, a.at(3))? else {
        return Ok(Value::text(""));
    };
    let rest = &text[start..];
    let end = delimiter(rest, a.text(2)?, a.at(4))?;
    Ok(Value::text(end.map_or("", |(end, _)| &rest[..end])))
}

fn positions(a: &[Value], parts: &[Arc<str>]) -> Cell {
    let text = a.text(0)?;
    let mut found: Vec<usize> = parts
        .iter()
        .filter(|part| !part.is_empty())
        .flat_map(|part| text.match_indices(&**part).map(|(at, _)| at))
        .map(|at| text[..at].chars().count())
        .collect();
    found.sort_unstable();
    found.dedup();
    let one = |at: Option<&usize>| Value::Number(at.map_or(-1.0, |at| *at as f64));
    Ok(match a.number_or(2, 0.0)? as i32 {
        0 => one(found.first()),
        1 => one(found.last()),
        _ => Value::list(found.iter().map(|at| Value::Number(*at as f64))),
    })
}

/// `#{0}` для списка и `#[имя]` для записи.
fn format(eval: &mut Eval<'_>, a: &[Value]) -> Cell {
    let culture = a.culture(2, eval)?;
    let mut output = String::new();
    let mut rest: &str = a.text(0)?;
    while let Some(at) = rest.find('#') {
        output.push_str(&rest[..at]);
        rest = &rest[at + 1..];
        let (close, is_list) = match rest.chars().next() {
            Some('{') => ('}', true),
            Some('[') => (']', false),
            _ => {
                output.push('#');
                continue;
            }
        };
        let end = rest.find(close).ok_or_else(|| {
            Fault::expression("шаблон не закрыт", "the format string is not closed")
        })?;
        let key = &rest[1..end];
        rest = &rest[end + 1..];
        let value = if is_list {
            let index: f64 = key.trim().parse().map_err(|_| beyond())?;
            crate::eval::element(a.at(1), &Value::Number(index), false)?
        } else {
            match option(a.at(1), key)? {
                Some(value) => value.clone(),
                None => crate::eval::field(a.at(1), key, false)?,
            }
        };
        if !value.is_null() {
            output.push_str(&super::convert::to_text(&value, culture)?);
        }
    }
    output.push_str(rest);
    Ok(Value::text(output))
}
