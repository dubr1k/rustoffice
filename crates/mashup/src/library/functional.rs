//! Сравнения, замены, разделители, сборщики и функции над любыми значениями.

use std::sync::Arc;

use super::{ANY, Arguments, Row, bound, names_of, pairs_of, values_of, wrong_type};
use crate::eval::{Eval, arithmetic, ascribed};
use crate::fault::Fault;
use crate::kind::{Base, Kind};
use crate::syntax::{Binary, quote_name};
use crate::table::{Names, Table};
use crate::value::{Cell, Record, Value};

macro_rules! operator {
    ($name:literal, $operator:ident) => {
        ($name, 2, 3, |_, a| {
            arithmetic(Binary::$operator, a.at(0), a.at(1))
        })
    };
}

pub(super) const TABLE: &[Row] = &[
    ("Combiner.CombineTextByDelimiter", 1, 2, |_, a| {
        let separator = a.text(0)?.clone();
        Ok(bound(1, 1, move |eval, a| {
            combine(eval, a, |at| if at > 0 { &separator } else { "" })
        }))
    }),
    ("Combiner.CombineTextByEachDelimiter", 1, 2, |_, a| {
        let signs = a.names(0)?;
        Ok(bound(1, 1, move |eval, a| {
            combine(eval, a, |at| {
                if at == 0 {
                    ""
                } else {
                    signs.get(at - 1).map_or("", |own| own)
                }
            })
        }))
    }),
    ("Combiner.CombineTextByLengths", 1, 2, |_, a| {
        let lengths = counts(a.at(0))?;
        Ok(bound(1, 1, move |_, a| {
            let mut output = String::new();
            for (item, length) in values_of(a.list(0)?)?.iter().zip(&lengths) {
                let text = std::slice::from_ref(item).text(0)?;
                output.extend(text.chars().chain(std::iter::repeat(' ')).take(*length));
            }
            Ok(Value::text(output))
        }))
    }),
    ("Comparer.Equals", 3, 3, |e, a| {
        let answer = e.call(a.at(0), &[a.at(1).clone(), a.at(2).clone()])?;
        Ok(Value::Logical(super::criteria::sign(&answer)?.is_eq()))
    }),
    ("Comparer.FromCulture", 1, 2, |_, a| {
        crate::culture::Culture::find(a.text(0)?)?;
        let name = if a.flag(1, false)? {
            "Comparer.OrdinalIgnoreCase"
        } else {
            "Comparer.Ordinal"
        };
        super::find(name).ok_or_else(unsupported)
    }),
    ("Comparer.Ordinal", 2, 2, |_, a| {
        Ok(number(a.at(0).compare(a.at(1))?))
    }),
    ("Comparer.OrdinalIgnoreCase", 2, 2, |_, a| {
        let fold = |value: &Value| match value {
            Value::Text(text) => Value::text(text.to_lowercase()),
            other => other.clone(),
        };
        Ok(number(fold(a.at(0)).compare(&fold(a.at(1)))?))
    }),
    ("Diagnostics.ActivityId", 0, 0, |_, _| Ok(Value::Null)),
    ("Diagnostics.Trace", 3, 4, |e, a| {
        if a.flag(3, false)? {
            e.call(a.at(2), &[])
        } else {
            Ok(a.at(2).clone())
        }
    }),
    ("Error.Record", 1, 5, |_, a| {
        Ok(Value::Record(Record::new(vec![
            ("Reason".into(), Ok(a.at(0).clone())),
            ("Message".into(), Ok(a.at(1).clone())),
            ("Detail".into(), Ok(a.at(2).clone())),
        ])?))
    }),
    ("Expression.Constant", 1, 1, |_, a| {
        constant(a.at(0)).map(Value::text)
    }),
    ("Expression.Evaluate", 1, 2, |e, a| {
        let expr = crate::syntax::parse(a.text(0)?)?;
        let scope = match a.at(1) {
            Value::Record(record) => record
                .fields()
                .map(|(name, cell)| Ok((name.clone(), cell.clone()?)))
                .collect::<Result<Vec<_>, Fault>>()?,
            _ => Vec::new(),
        };
        e.eval_with(&expr, scope)
    }),
    ("Expression.Identifier", 1, 1, |_, a| {
        Ok(Value::text(quote_name(a.text(0)?)))
    }),
    ("Function.From", 2, 2, |_, a| {
        let function = a.function(1)?.clone();
        Ok(bound(0, ANY, move |eval, a| {
            eval.call(&function, &[Value::list(a.iter().cloned())])
        }))
    }),
    ("Function.Invoke", 2, 2, |e, a| {
        let arguments = values_of(a.list(1)?)?;
        e.call(a.at(0), &arguments)
    }),
    ("Function.InvokeAfter", 2, 2, |e, a| e.call(a.at(0), &[])),
    ("Function.IsDataSource", 1, 1, |_, _| {
        Ok(Value::Logical(false))
    }),
    ("Function.ScalarVector", 2, 2, |_, a| {
        let function = a.function(1)?.clone();
        Ok(bound(0, ANY, move |eval, a| {
            let row = a.iter().cloned().map(Ok).collect();
            let table = Table::new(Names::numbered(a.len()), vec![row]);
            match eval.call(&function, &[Value::Table(table)])? {
                Value::List(items) => {
                    crate::eval::element(&Value::List(items), &Value::Number(0.0), false)
                }
                other => Ok(other),
            }
        }))
    }),
    ("Replacer.ReplaceText", 3, 3, |_, a| match a.at(0) {
        Value::Text(text) => {
            let (old, new) = (a.text(1)?, a.text(2)?);
            Ok(if old.is_empty() {
                a.at(0).clone()
            } else {
                Value::text(text.replace(&**old, new))
            })
        }
        other => Ok(other.clone()),
    }),
    ("Replacer.ReplaceValue", 3, 3, |_, a| {
        Ok(if a.at(0).equals(a.at(1))? {
            a.at(2).clone()
        } else {
            a.at(0).clone()
        })
    }),
    ("Splitter.SplitByNothing", 0, 0, |_, _| {
        Ok(bound(1, 1, |_, a| Ok(Value::list([a.at(0).clone()]))))
    }),
    ("Splitter.SplitTextByAnyDelimiter", 1, 3, |_, a| {
        let signs = a.names(0)?;
        let quoted = a.number_or(1, 1.0)? != 0.0;
        Ok(splitter(move |text| split_any(text, &signs, quoted)))
    }),
    ("Splitter.SplitTextByCharacterTransition", 2, 2, |_, a| {
        let (before, after) = (a.at(0).clone(), a.at(1).clone());
        Ok(bound(1, 1, move |eval, a| {
            if !a.has(0) {
                return Ok(Value::list([]));
            }
            let text = a.text(0)?;
            let mut parts = vec![String::new()];
            let mut last: Option<char> = None;
            for letter in text.chars() {
                if let Some(last) = last
                    && belongs(eval, &before, last)?
                    && belongs(eval, &after, letter)?
                {
                    parts.push(String::new());
                }
                if let Some(part) = parts.last_mut() {
                    part.push(letter);
                }
                last = Some(letter);
            }
            Ok(Value::list(parts.into_iter().map(Value::text)))
        }))
    }),
    ("Splitter.SplitTextByDelimiter", 1, 3, |_, a| {
        let sign = [a.text(0)?.clone()];
        let quoted = a.number_or(1, 1.0)? != 0.0;
        Ok(splitter(move |text| split_any(text, &sign, quoted)))
    }),
    ("Splitter.SplitTextByEachDelimiter", 1, 3, |_, a| {
        let signs = a.names(0)?;
        let from_end = a.flag(2, false)?;
        Ok(splitter(move |text| {
            let mut parts = Vec::new();
            let mut rest = text;
            for sign in &signs {
                let found = if from_end {
                    rest.rsplit_once(&**sign).map(|(rest, part)| (part, rest))
                } else {
                    rest.split_once(&**sign)
                };
                let Some((part, tail)) = found else {
                    break;
                };
                parts.push(part.to_owned());
                rest = tail;
            }
            parts.push(rest.to_owned());
            if from_end {
                parts.reverse();
            }
            parts
        }))
    }),
    ("Splitter.SplitTextByLengths", 1, 2, |_, a| {
        let lengths = counts(a.at(0))?;
        Ok(splitter(move |text| {
            let mut letters = text.chars();
            lengths
                .iter()
                .map(|length| letters.by_ref().take(*length).collect())
                .collect()
        }))
    }),
    ("Splitter.SplitTextByPositions", 1, 2, |_, a| {
        let places = counts(a.at(0))?;
        Ok(splitter(move |text| {
            let letters: Vec<char> = text.chars().collect();
            places
                .iter()
                .enumerate()
                .map(|(at, start)| {
                    let end = places.get(at + 1).copied().unwrap_or(letters.len());
                    let start = (*start).min(letters.len());
                    letters[start..end.clamp(start, letters.len())]
                        .iter()
                        .collect()
                })
                .collect()
        }))
    }),
    ("Splitter.SplitTextByRanges", 1, 2, |_, a| {
        let mut ranges = Vec::new();
        for pair in pairs_of(a.at(0))? {
            ranges.push((pair.count(0)?, pair.count(1)?));
        }
        Ok(splitter(move |text| {
            ranges
                .iter()
                .map(|(start, count)| text.chars().skip(*start).take(*count).collect())
                .collect()
        }))
    }),
    ("Splitter.SplitTextByRepeatedLengths", 1, 2, |_, a| {
        let length = a.count(0)?.max(1);
        Ok(splitter(move |text| {
            let letters: Vec<char> = text.chars().collect();
            letters
                .chunks(length)
                .map(|part| part.iter().collect())
                .collect()
        }))
    }),
    ("Splitter.SplitTextByWhitespace", 0, 1, |_, _| {
        Ok(splitter(|text| {
            text.split_whitespace().map(str::to_owned).collect()
        }))
    }),
    ("Type.Is", 2, 2, |_, a| {
        let (own, wanted) = (a.kind(0)?, a.kind(1)?);
        let fits = matches!(wanted.base, Base::Any) || own.name() == wanted.name();
        Ok(Value::Logical(
            fits && (wanted.is_nullable || !own.is_nullable),
        ))
    }),
    ("Type.IsNullable", 1, 1, |_, a| {
        Ok(Value::Logical(a.kind(0)?.is_nullable))
    }),
    ("Type.ListItem", 1, 1, |_, a| {
        let item = a
            .kind(0)?
            .parts
            .as_ref()
            .and_then(|own| own.first().cloned());
        Ok(Value::Type(item.map_or(Kind::ANY, |(_, kind)| kind)))
    }),
    ("Type.NonNullable", 1, 1, |_, a| {
        let mut kind = a.kind(0)?.clone();
        kind.is_nullable = false;
        if kind.base == Base::Any {
            kind.base = Base::AnyNonNull;
        }
        Ok(Value::Type(kind))
    }),
    ("Type.TableColumn", 2, 2, |_, a| {
        let name = a.text(1)?;
        a.kind(0)?
            .parts
            .iter()
            .flat_map(|parts| parts.iter())
            .find(|(own, _)| own == name)
            .map(|(_, kind)| Value::Type(kind.clone()))
            .ok_or_else(|| {
                Fault::expression(
                    format!("столбец {name} не найден"),
                    format!("the column {name} wasn't found"),
                )
            })
    }),
    ("Type.TableSchema", 1, 1, |e, a| {
        let Value::Type(kind) = a.at(0) else {
            return Err(wrong_type(a.at(0), "type"));
        };
        let parts = kind.parts.clone().unwrap_or_default();
        let (names, kinds): (Vec<_>, Vec<_>) = parts.iter().cloned().unzip();
        let table = Table::typed(Names::new(names)?, kinds.into(), Vec::new());
        let schema = super::find("Table.Schema").ok_or_else(unsupported)?;
        e.call(&schema, &[Value::Table(table)])
    }),
    ("Type.Union", 1, 1, |_, a| {
        let mut output: Option<Kind> = None;
        for value in values_of(a.list(0)?)? {
            let Value::Type(kind) = value else {
                return Err(wrong_type(&value, "type"));
            };
            output = Some(match output {
                None => kind,
                Some(own) if own == kind => own,
                Some(own) if own.name() == kind.name() => {
                    let is_nullable = own.is_nullable || kind.is_nullable;
                    let mut plain = Kind::named(own.name()).unwrap_or(Kind::ANY);
                    plain.is_nullable |= is_nullable;
                    plain
                }
                Some(_) => Kind::ANY,
            });
        }
        Ok(Value::Type(output.unwrap_or(Kind::new(Base::None))))
    }),
    operator!("Value.Add", Add),
    ("Value.As", 2, 2, |_, a| {
        ascribed(a.at(0).clone(), a.kind(1)?)
    }),
    ("Value.Compare", 2, 3, |_, a| {
        Ok(number(a.at(0).compare(a.at(1))?))
    }),
    operator!("Value.Divide", Divide),
    ("Value.Equals", 2, 3, |_, a| {
        Ok(Value::Logical(a.at(0).equals(a.at(1))?))
    }),
    ("Value.Firewall", 1, 1, |_, a| Ok(a.at(0).clone())),
    ("Value.FromText", 1, 2, |e, a| {
        let culture = a.culture(1, e)?;
        let Value::Text(text) = a.at(0) else {
            return Ok(a.at(0).clone());
        };
        for base in [Base::Number, Base::Logical, Base::Date, Base::DateTime] {
            if let Ok(value) = super::convert::convert(a.at(0), base, culture) {
                // Дата без времени не должна скрывать время.
                if base == Base::Date && text.contains(':') {
                    continue;
                }
                return Ok(value);
            }
        }
        Ok(a.at(0).clone())
    }),
    ("Value.Is", 2, 2, |_, a| {
        Ok(Value::Logical(a.kind(1)?.accepts(a.at(0))))
    }),
    ("Value.Metadata", 1, 1, |_, _| {
        Ok(Value::Record(Record::new(Vec::new())?))
    }),
    operator!("Value.Multiply", Multiply),
    ("Value.NullableEquals", 2, 3, |_, a| {
        if !a.has(0) || !a.has(1) {
            return Ok(Value::Null);
        }
        Ok(Value::Logical(a.at(0).equals(a.at(1))?))
    }),
    ("Value.RemoveMetadata", 1, 2, |_, a| Ok(a.at(0).clone())),
    ("Value.ReplaceMetadata", 2, 2, |_, a| Ok(a.at(0).clone())),
    ("Value.ReplaceType", 2, 2, |_, a| {
        match (a.at(0), a.kind(1)?) {
            (Value::Table(table), kind) => {
                let Some(parts) = &kind.parts else {
                    return Ok(a.at(0).clone());
                };
                if parts.len() != table.width() {
                    return Err(Fault::expression(
                        "в типе другое число столбцов",
                        "the type has a different number of columns",
                    ));
                }
                let (names, kinds): (Vec<_>, Vec<_>) = parts.iter().cloned().unzip();
                Ok(Value::Table(Table::typed(
                    Names::new(names)?,
                    kinds.into(),
                    table.rows.to_vec(),
                )))
            }
            (value, kind) => ascribed(value.clone(), kind),
        }
    }),
    operator!("Value.Subtract", Subtract),
    ("Value.Type", 1, 1, |_, a| {
        Ok(Value::Type(match a.at(0) {
            Value::Table(table) => Kind {
                parts: Some(
                    table
                        .names
                        .list()
                        .iter()
                        .cloned()
                        .zip(table.kinds.iter().cloned())
                        .collect(),
                ),
                ..Kind::new(Base::Table)
            },
            other => Kind::named(other.type_name()).unwrap_or(Kind::ANY),
        }))
    }),
    ("Uri.BuildQueryString", 1, 1, |e, a| {
        let mut parts = Vec::new();
        for (name, cell) in a.record(0)?.fields() {
            let text = super::convert::to_text(&cell.clone()?, e.culture)?;
            parts.push(format!("{}={}", escaped(name), escaped(&text)));
        }
        Ok(Value::text(parts.join("&")))
    }),
    ("Uri.Combine", 2, 2, |_, a| {
        let base = a.text(0)?.trim_end_matches('/');
        Ok(Value::text(format!(
            "{base}/{}",
            a.text(1)?.trim_start_matches('/')
        )))
    }),
    ("Uri.EscapeDataString", 1, 1, |_, a| {
        Ok(Value::text(escaped(a.text(0)?)))
    }),
];

fn unsupported() -> Fault {
    Fault::expression("функция недоступна", "the function is not available")
}

fn number(order: std::cmp::Ordering) -> Value {
    Value::Number(f64::from(order as i8))
}

fn escaped(text: &str) -> String {
    let mut output = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            output.push(char::from(byte));
        } else {
            output.push_str(&format!("%{byte:02X}"));
        }
    }
    output
}

fn counts(value: &Value) -> Result<Vec<usize>, Fault> {
    let Value::List(items) = value else {
        return Err(wrong_type(value, "list"));
    };
    let items = values_of(items)?;
    (0..items.len()).map(|at| items.count(at)).collect()
}

fn combine<'s>(eval: &mut Eval<'_>, a: &[Value], separator: impl Fn(usize) -> &'s str) -> Cell {
    let mut output = String::new();
    let mut count = 0;
    for item in values_of(a.list(0)?)? {
        // Пустые части пропускаются вместе с разделителем.
        if item.is_null() {
            continue;
        }
        output.push_str(separator(count));
        output.push_str(&super::convert::to_text(&item, eval.culture)?);
        count += 1;
    }
    Ok(Value::text(output))
}

fn splitter(split: impl Fn(&str) -> Vec<String> + Send + Sync + 'static) -> Value {
    bound(1, 1, move |_, a| {
        if !a.has(0) {
            return Ok(Value::list([]));
        }
        Ok(Value::list(split(a.text(0)?).into_iter().map(Value::text)))
    })
}

/// Делит по любому из знаков. При `quoted` кавычки защищают разделитель.
fn split_any(text: &str, signs: &[Arc<str>], quoted: bool) -> Vec<String> {
    let mut output = vec![String::new()];
    let mut rest = text;
    let mut in_quotes = false;
    while let Some(letter) = rest.chars().next() {
        let last = output.len() - 1;
        if quoted && letter == '"' {
            let is_start = !in_quotes && output[last].is_empty();
            if in_quotes && rest[1..].starts_with('"') {
                output[last].push('"');
                rest = &rest[2..];
                continue;
            }
            if in_quotes || is_start {
                in_quotes = !in_quotes;
                rest = &rest[1..];
                continue;
            }
        }
        let sign = signs
            .iter()
            .find(|sign| !in_quotes && !sign.is_empty() && rest.starts_with(&***sign));
        if let Some(sign) = sign {
            output.push(String::new());
            rest = &rest[sign.len()..];
        } else {
            output[last].push(letter);
            rest = &rest[letter.len_utf8()..];
        }
    }
    output
}

/// Знак входит в набор или подходит под условие.
fn belongs(eval: &mut Eval<'_>, rule: &Value, letter: char) -> Result<bool, Fault> {
    let letter = Value::text(letter.to_string());
    match rule {
        Value::Function(_) => crate::eval::logical(&eval.call(rule, &[letter])?),
        other => {
            let Value::Text(letter) = letter else {
                return Ok(false);
            };
            Ok(names_of(other)?.contains(&letter))
        }
    }
}

/// Запись значения выражением M.
fn constant(value: &Value) -> Result<String, Fault> {
    let inner = |cells: &[Cell]| -> Result<Vec<String>, Fault> {
        cells.iter().map(|cell| constant(&cell.clone()?)).collect()
    };
    Ok(match value {
        Value::Null => "null".to_owned(),
        Value::Logical(value) => value.to_string(),
        Value::Number(number) => match crate::number::number_text(*number).as_str() {
            "NaN" => "#nan".to_owned(),
            "Infinity" => "#infinity".to_owned(),
            "-Infinity" => "-#infinity".to_owned(),
            text => text.to_owned(),
        },
        Value::Text(text) => crate::syntax::quote_text(text),
        Value::Date(day) => {
            let (year, month, day) = crate::moment::civil(*day);
            format!("#date({year}, {month}, {day})")
        }
        Value::List(items) => format!("{{{}}}", inner(items)?.join(", ")),
        Value::Record(record) => {
            let mut parts = Vec::new();
            for (name, cell) in record.fields() {
                parts.push(format!(
                    "{} = {}",
                    quote_name(name),
                    constant(&cell.clone()?)?
                ));
            }
            format!("[{}]", parts.join(", "))
        }
        Value::Table(table) => {
            let names: Vec<_> = table
                .names
                .list()
                .iter()
                .map(|name| crate::syntax::quote_text(name))
                .collect();
            let mut rows = Vec::new();
            for row in table.rows.iter() {
                rows.push(format!("{{{}}}", inner(row)?.join(", ")));
            }
            format!("#table({{{}}}, {{{}}})", names.join(", "), rows.join(", "))
        }
        other => {
            return Err(Fault::expression(
                format!("тип {} нельзя записать выражением", other.type_name()),
                format!(
                    "a value of type {} has no constant expression",
                    other.type_name()
                ),
            ));
        }
    })
}
