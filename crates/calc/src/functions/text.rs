//! Текстовые функции. Позиции считаются в единицах UTF-16, как в Excel.

mod encoding;
mod number_value;

use std::sync::Arc;

use ro_i18n::Language;

use super::Row;
use super::wildcard::Pattern;
use crate::address::CellKey;
use crate::coerce;
use crate::eval::Call;
use crate::format::FormatCode;
use crate::numeric;
use crate::syntax::{ArrayLiteral, Expr, FormulaLocale, PrintStyle, print};
use crate::value::{Array, ErrorKind, Value};

type Output = Result<Value, ErrorKind>;

pub(super) const TABLE: &[Row] = &[
    ("LEN", "s", |c| {
        Ok(Value::Number(units(&c.text(0)?).len() as f64))
    }),
    ("LENB", "s", |c| {
        Ok(Value::Number(units(&c.text(0)?).len() as f64))
    }),
    ("LEFT", "ss?", |c| edge(c, true)),
    ("LEFTB", "ss?", |c| edge(c, true)),
    ("RIGHT", "ss?", |c| edge(c, false)),
    ("RIGHTB", "ss?", |c| edge(c, false)),
    ("MID", "sss", middle),
    ("MIDB", "sss", middle),
    ("REPLACE", "ssss", replace),
    ("REPLACEB", "ssss", replace),
    ("FIND", "sss?", |c| search(c, true)),
    ("FINDB", "sss?", |c| search(c, true)),
    ("SEARCH", "sss?", |c| search(c, false)),
    ("SEARCHB", "sss?", |c| search(c, false)),
    ("SUBSTITUTE", "ssss?", substitute),
    ("LOWER", "s", |c| Ok(Value::from(c.text(0)?.to_lowercase()))),
    ("UPPER", "s", |c| Ok(Value::from(c.text(0)?.to_uppercase()))),
    ("PROPER", "s", |c| {
        let text = c.text(0)?;
        let mut after_letter = false;
        let mut output = String::with_capacity(text.len());
        for symbol in text.chars() {
            if after_letter {
                output.extend(symbol.to_lowercase());
            } else {
                output.extend(symbol.to_uppercase());
            }
            after_letter = symbol.is_alphabetic();
        }
        Ok(Value::from(output))
    }),
    ("TRIM", "s", |c| {
        let text = c.text(0)?;
        // Неразрывный пробел TRIM не трогает.
        let words: Vec<&str> = text.split(' ').filter(|word| !word.is_empty()).collect();
        Ok(Value::from(words.join(" ")))
    }),
    ("CLEAN", "s", |c| {
        Ok(Value::from(
            c.text(0)?
                .chars()
                .filter(|symbol| *symbol >= ' ')
                .collect::<String>(),
        ))
    }),
    ("CHAR", "s", |c| {
        let code = c.integer(0)?;
        if !(1..=255).contains(&code) {
            return Err(ErrorKind::Value);
        }
        let symbol = encoding::decode(code as u8, &c.evaluator.book.environment);
        Ok(Value::from(symbol.to_string()))
    }),
    ("CODE", "s", |c| {
        let text = c.text(0)?;
        let symbol = text.chars().next().ok_or(ErrorKind::Value)?;
        let code = encoding::encode(symbol, &c.evaluator.book.environment);
        Ok(Value::Number(f64::from(code)))
    }),
    ("UNICHAR", "s", |c| {
        let code = c.integer(0)?;
        let symbol = u32::try_from(code)
            .ok()
            .filter(|code| *code > 0)
            .and_then(char::from_u32);
        Ok(Value::from(symbol.ok_or(ErrorKind::Value)?.to_string()))
    }),
    ("UNICODE", "s", |c| {
        let text = c.text(0)?;
        let symbol = text.chars().next().ok_or(ErrorKind::Value)?;
        Ok(Value::Number(f64::from(u32::from(symbol))))
    }),
    ("EXACT", "ss", |c| Ok(Value::Bool(c.text(0)? == c.text(1)?))),
    ("REPT", "ss", |c| {
        let text = c.text(0)?;
        let times = usize::try_from(c.integer(1)?).map_err(|_| ErrorKind::Value)?;
        if text.encode_utf16().count().saturating_mul(times) > 32_767 {
            return Err(ErrorKind::Value);
        }
        Ok(Value::from(text.repeat(times)))
    }),
    ("T", "r", |c| {
        Ok(match c.value(0) {
            Value::Error(kind) => return Err(kind),
            Value::Text(text) => Value::Text(text),
            _ => Value::text(""),
        })
    }),
    ("VALUE", "s", |c| {
        Ok(match c.value(0) {
            Value::Bool(_) => return Err(ErrorKind::Value),
            _ => Value::number(c.number(0)?),
        })
    }),
    ("NUMBERVALUE", "ss?s?", number_value::calculate),
    ("TEXT", "ss", |c| {
        let value = c.value(0);
        let code = c.text(1)?;
        let language = c.language();
        let date_1904 = c.evaluator.book.settings.date_1904;
        // Текст, похожий на число, форматируется как число.
        let value = match &value {
            Value::Error(kind) => return Err(*kind),
            Value::Blank | Value::Missing => Value::Number(0.0),
            Value::Text(text) => coerce::parse_number(text, language).map_or(value, Value::Number),
            // Логическое значение показывает текстовый раздел: `;;;@`.
            Value::Bool(flag) => Value::text(language.boolean(*flag)),
            _ => value,
        };
        if code.is_empty() {
            // Пустой формат прячет число, а текст остаётся собой.
            return Ok(match value {
                Value::Text(_) => value,
                _ => Value::text(""),
            });
        }
        let platform = c.evaluator.book.environment.platform;
        let format = FormatCode::for_text(&code, language, platform).ok_or(ErrorKind::Value)?;
        // Число, под которое не подошло ни одно условие, остаётся без формата.
        let format = match &value {
            Value::Number(number) if !format.covers(*number) => {
                FormatCode::parse("General", Language::English)
            }
            _ => format,
        };
        let shown = format.render_on(&value, language, date_1904, platform);
        if shown.text.starts_with("####") {
            Err(ErrorKind::Value)
        } else {
            Ok(Value::from(shown.text))
        }
    }),
    ("FIXED", "ss?s?", |c| {
        let digits = c.integer_or(1, 2)?.min(127) as i32;
        let plain = c.bool_or(2, false)?;
        let rounded = numeric::round(c.number(0)?, digits);
        Ok(Value::from(grouped(
            rounded,
            digits.max(0) as usize,
            !plain,
            &c.evaluator.book.environment,
        )))
    }),
    ("DOLLAR", "ss?", |c| {
        let digits = c.integer_or(1, 2)?.min(127) as i32;
        let rounded = numeric::round(c.number(0)?, digits);
        let language = c.language();
        let body = grouped(
            rounded.abs(),
            digits.max(0) as usize,
            true,
            &c.evaluator.book.environment,
        );
        Ok(Value::from(match (language, rounded < 0.0) {
            (Language::English, false) => format!("${body}"),
            (Language::English, true) => format!("(${body})"),
            (Language::Russian, false) => format!("{body} ₽"),
            (Language::Russian, true) => format!("-{body} ₽"),
        }))
    }),
    ("CONCATENATE", "s+", |c| {
        let mut output = String::new();
        for index in 0..c.len() {
            output.push_str(&c.text(index)?);
        }
        limited(output)
    }),
    ("CONCAT", "r+", |c| {
        let mut output = String::new();
        let language = c.language();
        for index in 0..c.len() {
            c.visit_by_rows(index, |value, _| {
                output.push_str(&coerce::to_text(value, language)?);
                if output.len() > 4 * 32_767 {
                    Err(ErrorKind::Value)
                } else {
                    Ok(())
                }
            })?;
        }
        limited(output)
    }),
    ("TEXTJOIN", "rsr+", join),
    ("TEXTBEFORE", "srs?s?s?r?", |c| around(c, true)),
    ("TEXTAFTER", "srs?s?s?r?", |c| around(c, false)),
    ("TEXTSPLIT", "srr?s?s?r?", split),
    ("ARRAYTOTEXT", "rs?", array_to_text),
    ("VALUETOTEXT", "ss?", |c| {
        let strict = strictness(c, 1)?;
        let value = c.value(0);
        let language = c.language();
        Ok(Value::from(printed(&value, strict, language)))
    }),
    ("ASC", "s", |c| width(c, narrow)),
    ("DBCS", "s", |c| width(c, wide)),
    ("JIS", "s", |c| {
        Ok(Value::from(
            c.text(0)?.chars().map(wide).collect::<String>(),
        ))
    }),
    ("PHONETIC", "r", |c| {
        let areas = c.areas(0)?;
        let [area] = areas.as_ref() else {
            return Err(ErrorKind::Na);
        };
        // У диапазона важна только первая ячейка.
        let first = CellKey::new(area.sheet, area.range.start);
        c.evaluator.read(first);
        if let Some(reading) = c.evaluator.book.reading(first) {
            return Ok(Value::Text(Arc::clone(reading)));
        }
        // В русском Excel на Mac без чтений возвращается #Н/Д.
        if c.evaluator
            .book
            .environment
            .platform
            .russian_mac(c.language())
        {
            return Err(ErrorKind::Na);
        }
        match c.value(0) {
            Value::Text(text) => Ok(Value::Text(text)),
            Value::Error(kind) => Err(kind),
            _ => Ok(Value::text("")),
        }
    }),
    ("BAHTTEXT", "s", |c| {
        Ok(Value::from(super::baht::spell(c.number(0)?)))
    }),
    ("ENCODEURL", "s", |c| {
        let mut output = String::new();
        for byte in c.text(0)?.bytes() {
            if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
                output.push(char::from(byte));
            } else {
                output.push_str(&format!("%{byte:02X}"));
            }
        }
        Ok(Value::from(output))
    }),
];

fn units(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

fn string(units: &[u16]) -> Value {
    Value::from(String::from_utf16_lossy(units))
}

fn limited(text: String) -> Output {
    if text.len() > 32_767 && units(&text).len() > 32_767 {
        Err(ErrorKind::Value)
    } else {
        Ok(Value::from(text))
    }
}

fn edge(call: &mut Call<'_, '_>, left: bool) -> Output {
    let text = units(&call.text(0)?);
    let count = call.integer_or(1, 1)?;
    if count < 0 {
        return Err(ErrorKind::Value);
    }
    let count = (count as usize).min(text.len());
    Ok(string(if left {
        &text[..count]
    } else {
        &text[text.len() - count..]
    }))
}

fn middle(call: &mut Call<'_, '_>) -> Output {
    let text = units(&call.text(0)?);
    let (start, count) = (call.integer(1)?, call.integer(2)?);
    if start < 1 || count < 0 {
        return Err(ErrorKind::Value);
    }
    let from = (start as usize - 1).min(text.len());
    let to = from.saturating_add(count as usize).min(text.len());
    Ok(string(&text[from..to]))
}

fn replace(call: &mut Call<'_, '_>) -> Output {
    let mut text = units(&call.text(0)?);
    let (start, count) = (call.integer(1)?, call.integer(2)?);
    if start < 1 || count < 0 {
        return Err(ErrorKind::Value);
    }
    let from = (start as usize - 1).min(text.len());
    let to = from.saturating_add(count as usize).min(text.len());
    text.splice(from..to, units(&call.text(3)?));
    if text.len() > 32_767 {
        return Err(ErrorKind::Value);
    }
    Ok(string(&text))
}

fn search(call: &mut Call<'_, '_>, exact: bool) -> Output {
    let (wanted, text) = (call.text(0)?, call.text(1)?);
    let start = call.integer_or(2, 1)?;
    if start < 1 {
        return Err(ErrorKind::Value);
    }
    // Начало и результат отсчитываются в одних и тех же единицах UTF-16.
    let from = start as usize - 1;
    let found = if exact {
        let (text, wanted) = (units(&text), units(&wanted));
        (from..=text.len()).find(|at| text[*at..].starts_with(&wanted))
    } else {
        Pattern::new(&wanted).find(&text, from)
    };
    Ok(Value::Number(found.ok_or(ErrorKind::Value)? as f64 + 1.0))
}

fn substitute(call: &mut Call<'_, '_>) -> Output {
    let (text, old, new) = (call.text(0)?, call.text(1)?, call.text(2)?);
    if old.is_empty() {
        return Ok(Value::Text(text));
    }
    if call.is_missing(3) {
        // Проверяем рост до replace. Две допустимые строки по 32 767
        // символов при замене каждой буквы могут дать миллиард символов.
        let growth = new
            .encode_utf16()
            .count()
            .saturating_sub(old.encode_utf16().count());
        if growth > 0 {
            let extra = text.matches(&*old).count().saturating_mul(growth);
            if text.encode_utf16().count().saturating_add(extra) > 32_767 {
                return Err(ErrorKind::Value);
            }
        }
        return limited(text.replace(&*old, &new));
    }
    let number = call.integer(3)?;
    if number < 1 {
        return Err(ErrorKind::Value);
    }
    match text.match_indices(&*old).nth(number as usize - 1) {
        Some((at, _)) => limited(format!("{}{new}{}", &text[..at], &text[at + old.len()..])),
        None => Ok(Value::Text(text)),
    }
}

/// Число с постоянным числом знаков и разделителями разрядов.
fn grouped(
    number: f64,
    places: usize,
    with_groups: bool,
    environment: &crate::Environment,
) -> String {
    let language = environment.language;
    let text = format!("{:.places$}", number.abs());
    let (whole, part) = text.split_once('.').unwrap_or((&text, ""));
    let mark = environment.platform.group_mark(language);
    let mut output = String::new();
    if number < 0.0 {
        output.push('-');
    }
    for (index, digit) in whole.chars().enumerate() {
        if with_groups && index > 0 && (whole.len() - index).is_multiple_of(3) {
            output.push(mark);
        }
        output.push(digit);
    }
    if !part.is_empty() {
        output.push(language.decimal());
        output.push_str(part);
    }
    output
}

/// Набор разделителей из аргумента: одно значение или массив.
fn delimiters(call: &mut Call<'_, '_>, index: usize) -> Result<Vec<String>, ErrorKind> {
    let language = call.language();
    let mut output = Vec::new();
    for cell in call.array(index)?.cells() {
        output.push(coerce::to_text(cell, language)?.to_string());
    }
    Ok(output)
}

fn join(call: &mut Call<'_, '_>) -> Output {
    let marks = delimiters(call, 0)?;
    let skip_empty = call.bool_or(1, true)?;
    let language = call.language();
    let mut parts: Vec<String> = Vec::new();
    for index in 2..call.len() {
        // Пустые ячейки важны, если их не просили пропускать.
        let cells: Vec<Value> = match call.raw(index).clone() {
            Value::Reference(areas) => {
                let mut cells = Vec::new();
                for area in areas.iter() {
                    cells.extend_from_slice(call.evaluator.array_of(*area)?.cells());
                }
                cells
            }
            Value::Array(array) => array.cells().to_vec(),
            other => vec![other],
        };
        for cell in cells {
            let text = coerce::to_text(&cell, language)?;
            if !(skip_empty && text.is_empty()) {
                parts.push(text.to_string());
            }
        }
    }
    let mut output = String::new();
    for (index, part) in parts.iter().enumerate() {
        if index > 0 {
            output.push_str(&marks[(index - 1) % marks.len()]);
        }
        output.push_str(part);
        if output.len() > 4 * 32_767 {
            return Err(ErrorKind::Value);
        }
    }
    limited(output)
}

/// Вхождения разделителей: начало и конец в байтах.
fn occurrences(text: &str, marks: &[String], ignore_case: bool) -> Vec<(usize, usize)> {
    let same = |a: &str, b: &str| a == b || (ignore_case && a.to_lowercase() == b.to_lowercase());
    let mut found = Vec::new();
    let mut at = 0;
    while at < text.len() {
        let rest = &text[at..];
        // Из подходящих разделителей выбираем самый длинный.
        let best = marks
            .iter()
            .filter(|mark| !mark.is_empty())
            .filter_map(|mark| {
                let count = mark.chars().count();
                let end = rest
                    .char_indices()
                    .nth(count)
                    .map_or(rest.len(), |(index, _)| index);
                (rest.chars().count() >= count && same(&rest[..end], mark)).then_some(end)
            })
            .max();
        match best {
            Some(length) => {
                found.push((at, at + length));
                at += length;
            }
            None => at += rest.chars().next().map_or(1, char::len_utf8),
        }
    }
    found
}

fn flag(call: &mut Call<'_, '_>, index: usize) -> Result<bool, ErrorKind> {
    match call.integer_or(index, 0)? {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(ErrorKind::Value),
    }
}

fn around(call: &mut Call<'_, '_>, before: bool) -> Output {
    let text = call.text(0)?;
    let marks = delimiters(call, 1)?;
    let instance = call.integer_or(2, 1)?;
    let ignore_case = flag(call, 3)?;
    let match_end = flag(call, 4)?;
    if instance == 0 || instance.unsigned_abs() as usize > units(&text).len().max(1) {
        return Err(ErrorKind::Value);
    }
    let mut found = occurrences(&text, &marks, ignore_case);
    if marks.iter().any(String::is_empty) {
        found.insert(
            0,
            if instance > 0 {
                (0, 0)
            } else {
                (text.len(), text.len())
            },
        );
    } else if match_end {
        // Начало или конец текста тоже считается разделителем.
        if instance > 0 {
            found.push((text.len(), text.len()));
        } else {
            found.insert(0, (0, 0));
        }
    }
    let index = if instance > 0 {
        Some(instance as usize - 1)
    } else {
        found.len().checked_sub(instance.unsigned_abs() as usize)
    };
    match index.and_then(|index| found.get(index)) {
        Some((start, end)) => Ok(Value::text(if before {
            &text[..*start]
        } else {
            &text[*end..]
        })),
        None if call.is_missing(5) => Err(ErrorKind::Na),
        None => Ok(call.value(5)),
    }
}

fn pieces<'t>(text: &'t str, marks: &[String], ignore_case: bool) -> Vec<&'t str> {
    let mut output = Vec::new();
    let mut last = 0;
    for (start, end) in occurrences(text, marks, ignore_case) {
        output.push(&text[last..start]);
        last = end;
    }
    output.push(&text[last..]);
    output
}

fn split(call: &mut Call<'_, '_>) -> Output {
    let text = call.text(0)?;
    let columns = if call.is_missing(1) {
        Vec::new()
    } else {
        delimiters(call, 1)?
    };
    let rows = if call.is_missing(2) {
        Vec::new()
    } else {
        delimiters(call, 2)?
    };
    let skip_empty = call.bool_or(3, false)?;
    let ignore_case = flag(call, 4)?;
    if columns.is_empty() && rows.is_empty()
        || columns.iter().chain(&rows).any(String::is_empty)
        || text.is_empty()
    {
        return Err(if text.is_empty() {
            ErrorKind::Calc
        } else {
            ErrorKind::Value
        });
    }
    let pad = if call.is_missing(5) {
        Value::Error(ErrorKind::Na)
    } else {
        call.value(5)
    };
    let kept = |part: &&str| !(skip_empty && part.is_empty());
    let table: Vec<Vec<&str>> = pieces(&text, &rows, ignore_case)
        .into_iter()
        .filter(kept)
        .map(|line| {
            pieces(line, &columns, ignore_case)
                .into_iter()
                .filter(kept)
                .collect()
        })
        .collect();
    let width = table.iter().map(Vec::len).max().unwrap_or(0);
    if width == 0 {
        return Err(ErrorKind::Calc);
    }
    Ok(Value::array(Array::from_fn(
        table.len(),
        width,
        |row, column| {
            table[row]
                .get(column)
                .map_or_else(|| pad.clone(), Value::text)
        },
    )))
}

fn strictness(call: &mut Call<'_, '_>, index: usize) -> Result<bool, ErrorKind> {
    flag(call, index)
}

fn printed(value: &Value, strict: bool, language: Language) -> String {
    match value {
        Value::Rich(rich) => printed(rich.plain(), strict, language),
        Value::Text(text) if strict => format!("\"{}\"", text.replace('"', "\"\"")),
        Value::Error(kind) => language.error(*kind).to_owned(),
        other => coerce::to_text(other, language)
            .map(|text| text.to_string())
            .unwrap_or_default(),
    }
}

fn array_to_text(call: &mut Call<'_, '_>) -> Output {
    let array = call.array(0)?;
    let strict = strictness(call, 1)?;
    let language = call.language();
    if strict {
        let literal = Expr::Array(ArrayLiteral {
            rows: array.rows(),
            columns: array.columns(),
            cells: array.cells().iter().cloned().map(Value::plain).collect(),
        });
        return limited(print(&literal, PrintStyle::display(language)));
    }
    let parts: Vec<String> = array
        .cells()
        .iter()
        .map(|cell| printed(cell, false, language))
        .collect();
    limited(parts.join(&format!("{} ", language.list())))
}

fn width(call: &mut Call<'_, '_>, convert: fn(char) -> char) -> Output {
    let text = call.text(0)?;
    let platform = call.evaluator.book.environment.platform;
    if platform.russian_mac(call.language()) {
        return Ok(Value::Text(text));
    }
    Ok(Value::from(text.chars().map(convert).collect::<String>()))
}

/// Полноширинные латиница и знаки в обычные.
fn narrow(symbol: char) -> char {
    match u32::from(symbol) {
        0x3000 => ' ',
        code @ 0xFF01..=0xFF5E => char::from_u32(code - 0xFEE0).unwrap_or(symbol),
        _ => symbol,
    }
}

fn wide(symbol: char) -> char {
    match u32::from(symbol) {
        0x20 => '\u{3000}',
        code @ 0x21..=0x7E => char::from_u32(code + 0xFEE0).unwrap_or(symbol),
        _ => symbol,
    }
}
