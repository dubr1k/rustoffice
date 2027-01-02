//! Функции `Uri.*`: сборка и разбор адресов.

use std::sync::Arc;

use super::{Arguments, Row};
use crate::fault::Fault;
use crate::value::{Cell, Record, Value};

pub(super) const TABLE: &[Row] = &[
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
    ("Uri.Parts", 1, 1, |_, a| uri(a.text(0)?)),
    ("Uri.EscapeDataString", 1, 1, |_, a| {
        Ok(Value::text(escaped(a.text(0)?)))
    }),
];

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

/// Части полного адреса.
fn uri(text: &str) -> Cell {
    let wrong = || {
        Fault::expression(
            "нужен полный адрес вида https://сайт/путь",
            "an absolute address such as https://site/path is expected",
        )
    };
    let (scheme, rest) = text.trim().split_once("://").ok_or_else(wrong)?;
    let (rest, fragment) = rest.split_once('#').unwrap_or((rest, ""));
    let (rest, query) = rest.split_once('?').unwrap_or((rest, ""));
    let (site, path) = match rest.find('/') {
        Some(at) => rest.split_at(at),
        None => (rest, "/"),
    };
    let (user, site) = site.rsplit_once('@').unwrap_or(("", site));
    let (user, password) = user.split_once(':').unwrap_or((user, ""));
    // У адреса IPv6 двоеточия есть и внутри скобок.
    let (host, port) = match site.rsplit_once(':') {
        Some((host, port)) if !port.contains(']') => (host, Some(port)),
        _ => (site, None),
    };
    if scheme.is_empty() || host.is_empty() {
        return Err(wrong());
    }
    let scheme = scheme.to_lowercase();
    let port = match port {
        Some(port) => f64::from(port.parse::<u16>().map_err(|_| wrong())?),
        None => match scheme.as_str() {
            "http" => 80.0,
            "https" => 443.0,
            "ftp" => 21.0,
            _ => -1.0,
        },
    };
    let mut pairs: Vec<(Arc<str>, Cell)> = Vec::new();
    for pair in query.split('&').filter(|own| !own.is_empty()) {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        let (name, value) = (unescaped(name), Value::text(unescaped(value)));
        // Повторное имя собирает значения в список.
        match pairs.iter_mut().find(|(own, _)| **own == *name) {
            Some((_, Ok(Value::List(list)))) => {
                *list = list.iter().cloned().chain([Ok(value)]).collect();
            }
            Some((_, own)) => {
                let first = own.clone()?;
                *own = Ok(Value::list([first, value]));
            }
            None => pairs.push((name.into(), Ok(value))),
        }
    }
    let text = |own: &str| Ok(Value::text(own));
    Ok(Value::Record(Record::new(vec![
        ("Scheme".into(), text(&scheme)),
        ("Host".into(), text(&host.to_lowercase())),
        ("Port".into(), Ok(Value::Number(port))),
        ("Path".into(), text(path)),
        ("Query".into(), Ok(Value::Record(Record::new(pairs)?))),
        ("Fragment".into(), text(fragment)),
        ("UserName".into(), text(&unescaped(user))),
        ("Password".into(), text(&unescaped(password))),
    ])?))
}

/// Текст из адреса: `%D0%90` и `+`.
fn unescaped(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut output = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let code = text.get(at + 1..at + 3);
        let code = code.and_then(|own| u8::from_str_radix(own, 16).ok());
        match (bytes[at], code) {
            (b'%', Some(byte)) => {
                output.push(byte);
                at += 2;
            }
            (b'+', _) => output.push(b' '),
            (byte, _) => output.push(byte),
        }
        at += 1;
    }
    String::from_utf8_lossy(&output).into_owned()
}
