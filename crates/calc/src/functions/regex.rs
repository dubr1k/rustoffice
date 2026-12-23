//! Регулярные выражения REGEXTEST, REGEXEXTRACT и REGEXREPLACE.
//!
//! Excel использует PCRE2. Здесь работает `fancy-regex` с просмотром вокруг и
//! обратными ссылками. Число шагов ограничено, чтобы выражение из чужого файла
//! не могло остановить расчёт.

mod calls;

use fancy_regex::{Captures, Regex, RegexBuilder};

use super::Row;
use crate::eval::Call;
use crate::value::{Array, ErrorKind, Value};

type Output = Result<Value, ErrorKind>;

const MAX_STEPS: usize = 200_000;
/// Рекурсивная группа разворачивается при подготовке выражения.
const MAX_PROGRAM: usize = 100_000;

pub(super) const TABLE: &[Row] = &[
    ("REGEXTEST", "sss?", |c| {
        let regex = pattern(c, 2)?;
        let text = c.text(0)?;
        Ok(Value::Bool(
            regex.is_match(&*text).map_err(|_| ErrorKind::Value)?,
        ))
    }),
    ("REGEXEXTRACT", "sss?s?", extract),
    ("REGEXREPLACE", "ssss?s?", replace),
];

pub(super) fn compile(pattern: &str, ignore_case: bool) -> Result<Regex, ErrorKind> {
    RegexBuilder::new(&calls::translate(pattern))
        .case_insensitive(ignore_case)
        .backtrack_limit(MAX_STEPS)
        .max_prog_size(MAX_PROGRAM)
        .build()
        .map_err(|_| ErrorKind::Value)
}

pub(super) fn is_match(regex: &Regex, text: &str) -> bool {
    regex.is_match(text).unwrap_or(false)
}

/// Выражение из второго аргумента. Ноль означает учёт регистра.
fn pattern(call: &mut Call<'_, '_>, case: usize) -> Result<Regex, ErrorKind> {
    let text = call.text(1)?;
    let ignore_case = match call.integer_or(case, 0)? {
        0 => false,
        1 => true,
        _ => return Err(ErrorKind::Value),
    };
    compile(&text, ignore_case)
}

fn found<'t>(regex: &Regex, text: &'t str) -> Result<Vec<Captures<'t, str>>, ErrorKind> {
    regex
        .captures_iter(text)
        .collect::<Result<_, _>>()
        .map_err(|_| ErrorKind::Value)
}

fn extract(call: &mut Call<'_, '_>) -> Output {
    let regex = pattern(call, 3)?;
    let text = call.text(0)?;
    let mode = call.integer_or(2, 0)?;
    let matches = found(&regex, &text)?;
    let first = matches.first().ok_or(ErrorKind::Na)?;
    let whole =
        |captures: &Captures<'_, str>| Value::text(captures.get(0).map_or("", |m| m.as_str()));
    Ok(match mode {
        0 => whole(first),
        1 => Value::array(Array::column(matches.iter().map(whole).collect())),
        2 if first.len() > 1 => Value::array(Array::row(
            (1..first.len())
                .map(|index| Value::text(first.get(index).map_or("", |m| m.as_str())))
                .collect(),
        )),
        2 => whole(first),
        _ => return Err(ErrorKind::Value),
    })
}

fn replace(call: &mut Call<'_, '_>) -> Output {
    let regex = pattern(call, 4)?;
    let text = call.text(0)?;
    let replacement = call.text(2)?;
    let occurrence = call.integer_or(3, 0)?;
    let matches = found(&regex, &text)?;
    let chosen: Option<usize> = match occurrence {
        0 => None,
        n if n > 0 => Some(n as usize - 1),
        n => match matches.len().checked_sub(n.unsigned_abs() as usize) {
            Some(index) => Some(index),
            None => return Ok(Value::Text(text)),
        },
    };
    let mut output = String::with_capacity(text.len());
    let mut last = 0;
    for (index, captures) in matches.iter().enumerate() {
        let Some(whole) = captures.get(0) else {
            continue;
        };
        if chosen.is_some_and(|wanted| wanted != index) {
            continue;
        }
        output.push_str(&text[last..whole.start()]);
        expand(&replacement, captures, &mut output);
        last = whole.end();
        if output.len() > 4 * 32_767 {
            return Err(ErrorKind::Value);
        }
    }
    output.push_str(&text[last..]);
    Ok(Value::from(output))
}

/// Подставляет `$1` и `${имя}`. `$$` означает знак доллара.
fn expand(template: &str, captures: &Captures<'_, str>, output: &mut String) {
    let mut rest = template;
    while let Some(at) = rest.find('$') {
        output.push_str(&rest[..at]);
        rest = &rest[at + 1..];
        if let Some(tail) = rest.strip_prefix('$') {
            output.push('$');
            rest = tail;
            continue;
        }
        let (name, tail) = match rest
            .strip_prefix('{')
            .and_then(|inner| inner.split_once('}'))
        {
            Some(found) => found,
            None => rest
                .split_at(rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len()),
        };
        if name.is_empty() {
            output.push('$');
            continue;
        }
        let group = match name.parse::<usize>() {
            Ok(index) => captures.get(index),
            Err(_) => captures.name(name),
        };
        output.push_str(group.map_or("", |m| m.as_str()));
        rest = tail;
    }
    output.push_str(rest);
}
