//! Строки. Длины и места считаются в знаках.

use std::rc::Rc;

use ro_codecs::charset::Charset;
use ro_i18n::Language;

use super::{Arguments, Function, dates, format, plain};
use crate::fault::Fault;
use crate::value::{Array, Kind, Order, Rules, Text, Value};

/// Длиннее строку за один вызов не построить.
const MAX_SIZE: usize = 64 * 1024 * 1024;

/// Параметры `FormatNumber` и похожих функций.
const NUMBER: &[&str] = &[
    "expression",
    "numdigitsafterdecimal",
    "includeleadingdigit",
    "useparensfornegativenumbers",
    "groupdigits",
];

/// Кодировка, в которой система считает однобайтовые знаки.
fn charset(rules: Rules) -> Charset {
    let page = match rules.locale.language {
        Language::Russian => 1251,
        Language::English => 1252,
    };
    Charset::by_code_page(page).unwrap_or(Charset::UTF_8)
}

type Output = Result<Value, Fault>;

pub(super) static TABLE: &[Function] = &[
    plain("asc", &["string"], 1, |rules, own| {
        let own = Arguments::new(rules, own).text(0)?;
        let letter = own.chars().next().ok_or(Fault::ARGUMENT)?;
        // Знака нет в кодировке системы — Office отвечает вопросом.
        let (bytes, _) = charset(rules).encode(letter.encode_utf8(&mut [0; 4]));
        let byte = <[u8; 1]>::try_from(bytes).map_or(b'?', |[own]| own);
        Ok(Value::Integer(byte.into()))
    }),
    plain("ascw", &["string"], 1, code),
    plain("chr", &["charcode"], 1, |rules, own| {
        let code = Arguments::new(rules, own).long(0)?;
        let code = u8::try_from(code).map_err(|_| Fault::ARGUMENT)?;
        Ok(Value::text(charset(rules).decode(&[code]).0))
    }),
    plain("chrw", &["charcode"], 1, letter),
    plain(
        "filter",
        &["sourcearray", "match", "include", "compare"],
        2,
        filter,
    ),
    plain(
        "format",
        &["expression", "format", "firstdayofweek", "firstweekofyear"],
        1,
        shown,
    ),
    plain("formatcurrency", NUMBER, 1, |rules, own| {
        format::number(rules, own, format::Look::Currency)
    }),
    plain(
        "formatdatetime",
        &["expression", "namedformat"],
        1,
        format::moment,
    ),
    plain("formatnumber", NUMBER, 1, |rules, own| {
        format::number(rules, own, format::Look::Number)
    }),
    plain("formatpercent", NUMBER, 1, |rules, own| {
        format::number(rules, own, format::Look::Percent)
    }),
    plain(
        "instr",
        &["start", "string1", "string2", "compare"],
        2,
        position,
    ),
    plain(
        "instrrev",
        &["stringcheck", "stringmatch", "start", "compare"],
        2,
        last_position,
    ),
    plain("join", &["sourcearray", "delimiter"], 1, join),
    plain("lcase", &["string"], 1, |rules, own| {
        each(rules, own, |text| text.to_lowercase())
    }),
    plain("left", &["string", "length"], 2, left),
    plain("len", &["expression"], 1, length),
    plain("lenb", &["expression"], 1, |rules, own| {
        let own = length(rules, own)?;
        match own {
            Value::Null => Ok(own),
            own => Ok(Value::Long(own.long(rules.locale)?.saturating_mul(2))),
        }
    }),
    plain("ltrim", &["string"], 1, |rules, own| {
        each(rules, own, |text| text.trim_start_matches(' ').to_owned())
    }),
    plain("mid", &["string", "start", "length"], 2, middle),
    plain(
        "replace",
        &["expression", "find", "replace", "start", "count", "compare"],
        3,
        replace,
    ),
    plain("right", &["string", "length"], 2, right),
    plain("rtrim", &["string"], 1, |rules, own| {
        each(rules, own, |text| text.trim_end_matches(' ').to_owned())
    }),
    plain("space", &["number"], 1, |rules, own| {
        repeated(' ', Arguments::new(rules, own).size(0)?)
    }),
    plain(
        "split",
        &["expression", "delimiter", "limit", "compare"],
        1,
        split,
    ),
    plain("strcomp", &["string1", "string2", "compare"], 2, compare),
    plain("strconv", &["string", "conversion", "lcid"], 2, convert),
    plain("string", &["number", "character"], 2, fill),
    plain("strreverse", &["expression"], 1, |rules, own| {
        each(rules, own, |text| text.chars().rev().collect())
    }),
    plain("trim", &["string"], 1, |rules, own| {
        each(rules, own, |text| text.trim_matches(' ').to_owned())
    }),
    plain("ucase", &["string"], 1, |rules, own| {
        each(rules, own, |text| text.to_uppercase())
    }),
];

/// Преобразование одного текста. Null остаётся Null.
fn each(rules: Rules, own: &[Value], change: impl Fn(&str) -> String) -> Output {
    let own = Arguments::new(rules, own);
    if own.is_null(0) {
        return Ok(Value::Null);
    }
    Ok(Value::text(change(&own.text(0)?)))
}

/// Порядок сравнения из необязательного аргумента.
fn order(rules: Rules, own: &Arguments<'_>, at: usize) -> Result<Order, Fault> {
    match own.get(at) {
        None => Ok(rules.order),
        Some(own) => match own.whole()? {
            0 => Ok(Order::Binary),
            1 | 2 => Ok(Order::Text),
            -1 => Ok(rules.order),
            _ => Err(Fault::ARGUMENT),
        },
    }
}

/// Первые знаки текста.
fn head(text: &str, count: usize) -> &str {
    let end = text
        .char_indices()
        .nth(count)
        .map_or(text.len(), |(at, _)| at);
    &text[..end]
}

/// Текст без первых знаков.
fn tail(text: &str, count: usize) -> &str {
    &text[head(text, count).len()..]
}

fn code(rules: Rules, own: &[Value]) -> Output {
    let text = Arguments::new(rules, own).text(0)?;
    let letter = text.chars().next().ok_or(Fault::ARGUMENT)?;
    let mut units = [0; 2];
    let unit = letter.encode_utf16(&mut units)[0];
    // Коды выше 32767 VBA отдаёт отрицательными.
    Ok(Value::Integer(unit.cast_signed()))
}

fn letter(rules: Rules, own: &[Value]) -> Output {
    let code = Arguments::new(rules, own).long(0)?;
    let code = if code < 0 { code + 65_536 } else { code };
    let code = u32::try_from(code).map_err(|_| Fault::ARGUMENT)?;
    let letter = char::from_u32(code).ok_or(Fault::ARGUMENT)?;
    Ok(Value::text(letter.to_string()))
}

fn length(rules: Rules, own: &[Value]) -> Output {
    let own = Arguments::new(rules, own);
    Ok(match own.value(0)? {
        Value::Null => Value::Null,
        // У числа с объявленным типом это размер в памяти, но узнать об
        // объявлении здесь нельзя: длина записи полезнее.
        value => Value::count(value.to_text(own.locale)?.size()),
    })
}

fn left(rules: Rules, own: &[Value]) -> Output {
    let own = Arguments::new(rules, own);
    if own.is_null(0) {
        return Ok(Value::Null);
    }
    Ok(Value::from(head(&own.text(0)?, own.size(1)?)))
}

fn right(rules: Rules, own: &[Value]) -> Output {
    let own = Arguments::new(rules, own);
    if own.is_null(0) {
        return Ok(Value::Null);
    }
    let text = own.text(0)?;
    let skip = text.size().saturating_sub(own.size(1)?);
    Ok(Value::from(tail(&text, skip)))
}

fn middle(rules: Rules, own: &[Value]) -> Output {
    let own = Arguments::new(rules, own);
    if own.is_null(0) {
        return Ok(Value::Null);
    }
    let text = own.text(0)?;
    let from = own.size(1)?.checked_sub(1).ok_or(Fault::ARGUMENT)?;
    let size = match own.get(2) {
        Some(_) => own.size(2)?,
        None => usize::MAX,
    };
    // Строку из латинских букв можно резать без счёта знаков.
    let rest = match text.is_ascii() {
        true => &text[from.min(text.len())..],
        false => tail(&text, from),
    };
    Ok(Value::from(head(rest, size)))
}

fn repeated(letter: char, count: usize) -> Output {
    let size = count.checked_mul(letter.len_utf8());
    if size.is_none_or(|size| size > MAX_SIZE) {
        return Err(Fault::STRING);
    }
    Ok(Value::text(letter.to_string().repeat(count)))
}

fn fill(rules: Rules, own: &[Value]) -> Output {
    let count = Arguments::new(rules, own).size(0)?;
    let letter = match &own[1] {
        Value::Text(text) => text.chars().next().ok_or(Fault::ARGUMENT)?,
        code => {
            let code = u8::try_from(code.whole()?.rem_euclid(256)).unwrap_or_default();
            let own = charset(rules).decode(&[code]).0.chars().next();
            own.ok_or(Fault::ARGUMENT)?
        }
    };
    repeated(letter, count)
}

/// Место образца в байтах. Без учёта регистра сравниваются знаки по одному:
/// у строчной и заглавной буквы длина записи бывает разной.
fn found(text: &str, part: &str, order: Order) -> Option<(usize, usize)> {
    if order == Order::Binary {
        return text.find(part).map(|at| (at, at + part.len()));
    }
    let same = |a: char, b: char| a == b || a.to_lowercase().eq(b.to_lowercase());
    text.char_indices()
        .map(|(at, _)| at)
        .chain([text.len()])
        .find_map(|at| {
            let mut own = text[at..].char_indices();
            let mut end = at;
            for wanted in part.chars() {
                let (offset, letter) = own.next()?;
                if !same(letter, wanted) {
                    return None;
                }
                end = at + offset + letter.len_utf8();
            }
            Some((at, end))
        })
}

fn position(rules: Rules, own: &[Value]) -> Output {
    // Первый аргумент — место начала, если всего их три или это число.
    let has_start = own.get(2).is_some_and(|own| !matches!(own, Value::Missing));
    let shifted: Vec<Value>;
    let own = if has_start {
        Arguments::new(rules, own)
    } else {
        shifted = std::iter::once(Value::Integer(1))
            .chain(own.iter().cloned())
            .collect();
        Arguments::new(rules, &shifted)
    };
    if own.is_null(1) || own.is_null(2) {
        return Ok(Value::Null);
    }
    let start = own.size(0)?.checked_sub(1).ok_or(Fault::ARGUMENT)?;
    let (text, part) = (own.text(1)?, own.text(2)?);
    let order = order(rules, &own, 3)?;
    if start > text.size() || text.is_empty() {
        return Ok(Value::Long(0));
    }
    let rest = tail(&text, start);
    let at = found(rest, &part, order);
    Ok(Value::Long(at.map_or(0, |(at, _)| {
        (start + rest[..at].chars().count()) as i32 + 1
    })))
}

fn last_position(rules: Rules, own: &[Value]) -> Output {
    let own = Arguments::new(rules, own);
    if own.is_null(0) || own.is_null(1) {
        return Ok(Value::Null);
    }
    let (text, part) = (own.text(0)?, own.text(1)?);
    let start = own.long_or(2, -1)?;
    let order = order(rules, &own, 3)?;
    let size = text.size();
    let limit = match start {
        -1 => size,
        start => usize::try_from(start)
            .ok()
            .filter(|own| *own > 0)
            .ok_or(Fault::ARGUMENT)?,
    };
    if text.is_empty() || limit > size {
        return Ok(Value::Long(0));
    }
    if part.is_empty() {
        return Ok(Value::Long(limit as i32));
    }
    let text = head(&text, limit);
    let mut last = 0;
    let (mut at, mut letters) = (0, 0);
    while let Some((from, _)) = found(&text[at..], &part, order) {
        letters += text[at..at + from].chars().count() + 1;
        last = letters;
        at += from;
        at += text[at..].chars().next().map_or(1, char::len_utf8);
    }
    Ok(Value::Long(last as i32))
}

fn replace(rules: Rules, own: &[Value]) -> Output {
    let own = Arguments::new(rules, own);
    let (text, part, new) = (own.text(0)?, own.text(1)?, own.text(2)?);
    let start = usize::try_from(own.long_or(3, 1)? - 1).map_err(|_| Fault::ARGUMENT)?;
    let count = own.long_or(4, -1)?;
    let mut left = usize::try_from(count).unwrap_or(usize::MAX);
    let order = order(rules, &own, 5)?;
    let mut rest = tail(&text, start);
    if part.is_empty() {
        return Ok(Value::from(rest));
    }
    let mut output = String::with_capacity(rest.len());
    while left > 0
        && let Some((from, to)) = found(rest, &part, order)
    {
        output.push_str(&rest[..from]);
        output.push_str(&new);
        if output.len() > MAX_SIZE {
            return Err(Fault::STRING);
        }
        rest = &rest[to..];
        left -= 1;
    }
    output.push_str(rest);
    Ok(Value::text(output))
}

fn texts(items: Vec<Value>) -> Value {
    Value::Array(Rc::new(Array::list(Kind::Text, 0, items)))
}

fn split(rules: Rules, own: &[Value]) -> Output {
    let own = Arguments::new(rules, own);
    let text = own.text(0)?;
    let part = own
        .get(1)
        .map_or(Ok(Text::from(" ")), |own| own.to_text(rules.locale))?;
    let limit = usize::try_from(own.long_or(2, -1)?).unwrap_or(usize::MAX);
    let order = order(rules, &own, 3)?;
    if text.is_empty() || limit == 0 {
        return Ok(texts(Vec::new()));
    }
    let mut output = Vec::new();
    let mut rest = &*text;
    while !part.is_empty()
        && output.len() + 1 < limit
        && let Some((from, to)) = found(rest, &part, order)
    {
        output.push(Value::from(&rest[..from]));
        rest = &rest[to..];
    }
    output.push(Value::from(rest));
    Ok(texts(output))
}

fn list(value: &Value) -> Result<&[Value], Fault> {
    match value {
        Value::Array(own) if own.bounds().len() == 1 => Ok(own.items()),
        _ => Err(Fault::TYPE),
    }
}

fn join(rules: Rules, own: &[Value]) -> Output {
    let own = Arguments::new(rules, own);
    let part = own
        .get(1)
        .map_or(Ok(Text::from(" ")), |own| own.to_text(rules.locale))?;
    let mut output = String::new();
    for (at, value) in list(own.value(0)?)?.iter().enumerate() {
        if at > 0 {
            output.push_str(&part);
        }
        output.push_str(&value.to_text(rules.locale)?);
        if output.len() > MAX_SIZE {
            return Err(Fault::STRING);
        }
    }
    Ok(Value::text(output))
}

fn filter(rules: Rules, own: &[Value]) -> Output {
    let own = Arguments::new(rules, own);
    let part = own.text(1)?;
    let includes = own.truth_or(2, true)?;
    let order = order(rules, &own, 3)?;
    let mut output = Vec::new();
    for value in list(own.value(0)?)? {
        let text = value.to_text(rules.locale)?;
        if found(&text, &part, order).is_some() == includes {
            output.push(Value::Text(text));
        }
    }
    Ok(texts(output))
}

fn compare(rules: Rules, own: &[Value]) -> Output {
    let own = Arguments::new(rules, own);
    if own.is_null(0) || own.is_null(1) {
        return Ok(Value::Null);
    }
    let order = order(rules, &own, 2)?.compare(&own.text(0)?, &own.text(1)?);
    Ok(Value::Integer(order as i16))
}

fn convert(rules: Rules, own: &[Value]) -> Output {
    let own = Arguments::new(rules, own);
    if own.is_null(0) {
        return Ok(Value::Null);
    }
    let text = own.text(0)?;
    Ok(Value::text(match own.long(1)? {
        1 => text.to_uppercase(),
        2 => text.to_lowercase(),
        3 => {
            let mut is_start = true;
            let mut output = String::with_capacity(text.len());
            for letter in text.chars() {
                match is_start {
                    true => output.extend(letter.to_uppercase()),
                    false => output.extend(letter.to_lowercase()),
                }
                is_start = letter.is_whitespace() || letter == '\0';
            }
            output
        }
        // Перевод в байты и обратно нужен только внешним функциям.
        _ => return Err(Fault::ARGUMENT),
    }))
}

fn shown(rules: Rules, own: &[Value]) -> Output {
    let own = Arguments::new(rules, own);
    let code = own
        .get(1)
        .map(|own| own.to_text(rules.locale))
        .transpose()?;
    let week = dates::Week::of(&own, 2, 3)?;
    format::format(
        own.value(0)?,
        code.as_deref().unwrap_or(""),
        rules.locale,
        week,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Locale;

    fn call(language: Language, name: &str, own: &[Value]) -> Output {
        let rules = Rules {
            locale: Locale { language },
            order: Order::Binary,
        };
        let function = TABLE.iter().find(|function| function.name == name);
        let super::super::Work::Plain(work) = function.unwrap().work else {
            panic!("функции не нужна машина");
        };
        work(rules, own)
    }

    #[test]
    fn single_byte_codes_follow_the_system() {
        let shown = |language, code: i32| {
            let own = call(language, "chr", &[Value::Long(code)]);
            own.map(|own| own.to_text(Locale { language }).unwrap().to_string())
        };
        assert_eq!(shown(Language::Russian, 192).unwrap(), "А");
        assert_eq!(shown(Language::English, 192).unwrap(), "À");
        assert_eq!(shown(Language::Russian, 150).unwrap(), "–");
        assert!(shown(Language::Russian, 300).is_err());
        let code = |text| call(Language::Russian, "asc", &[Value::from(text)]).unwrap();
        assert_eq!(code("А").whole().unwrap(), 192);
        assert_eq!(code("漢").whole().unwrap(), 63);
    }

    #[test]
    fn numbers_are_shown_with_chosen_digits() {
        let shown = |language, name, own: &[f64]| {
            let own: Vec<Value> = own.iter().map(|own| Value::Double(*own)).collect();
            let text = call(language, name, &own).unwrap();
            text.to_text(Locale { language }).unwrap().to_string()
        };
        let english = |name, own: &[f64]| shown(Language::English, name, own);
        assert_eq!(english("formatnumber", &[1234.567]), "1,234.57");
        assert_eq!(english("formatnumber", &[1234.567, 1.0]), "1,234.6");
        assert_eq!(
            english("formatnumber", &[-0.5, 1.0, 0.0, -1.0, 0.0]),
            "(.5)"
        );
        assert_eq!(
            english("formatnumber", &[1234.5, 0.0, -2.0, -2.0, 0.0]),
            "1235"
        );
        assert_eq!(english("formatpercent", &[0.256, 1.0]), "25.6%");
        assert_eq!(english("formatcurrency", &[-5.0]), "($5.00)");
        let russian = shown(Language::Russian, "formatcurrency", &[1234.5]);
        assert_eq!(russian, "1\u{a0}234,50 ₽");
        assert_eq!(english("formatdatetime", &[46_379.75, 2.0]), "12/23/2026");
        assert_eq!(english("formatdatetime", &[46_379.75, 4.0]), "18:00");
    }
}
