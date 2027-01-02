//! Чтение и запись JSON. Порядок полей сохраняется.

use std::collections::HashMap;
use std::sync::Arc;

use crate::fault::Fault;
use crate::moment;
use crate::table::Names;
use crate::value::{Cell, Record, Value};

/// Глубже вложенный документ не читается.
const MAX_DEPTH: usize = 256;

pub(super) fn parse(text: &str) -> Cell {
    let mut reader = Reader {
        text,
        at: 0,
        depth: 0,
    };
    let value = reader.value()?;
    reader.space();
    if reader.at < text.len() {
        return Err(reader.wrong());
    }
    Ok(value)
}

struct Reader<'a> {
    text: &'a str,
    at: usize,
    depth: usize,
}

impl Reader<'_> {
    fn wrong(&self) -> Fault {
        Fault::format(
            format!("JSON записан с ошибкой, знак {}", self.at + 1),
            format!("we found an invalid JSON input at offset {}", self.at),
        )
    }

    fn space(&mut self) {
        let rest = &self.text[self.at..];
        self.at += rest.len()
            - rest
                .trim_start_matches([' ', '\t', '\r', '\n', '\u{feff}'])
                .len();
    }

    fn take(&mut self, sign: &str) -> bool {
        self.space();
        let found = self.text[self.at..].starts_with(sign);
        if found {
            self.at += sign.len();
        }
        found
    }

    fn value(&mut self) -> Cell {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(self.wrong());
        }
        self.space();
        let value = match self.text.as_bytes().get(self.at) {
            Some(b'{') => self.object(),
            Some(b'[') => self.array(),
            Some(b'"') => self.string().map(|text| Value::Text(text.into())),
            Some(b'-' | b'0'..=b'9') => {
                let rest = &self.text[self.at..];
                let length = rest
                    .find(|own: char| !matches!(own, '0'..='9' | '-' | '+' | '.' | 'e' | 'E'))
                    .unwrap_or(rest.len());
                let number = rest[..length].parse().map_err(|_| self.wrong())?;
                self.at += length;
                Ok(Value::Number(number))
            }
            _ if self.take("true") => Ok(Value::Logical(true)),
            _ if self.take("false") => Ok(Value::Logical(false)),
            _ if self.take("null") => Ok(Value::Null),
            _ => Err(self.wrong()),
        };
        self.depth -= 1;
        value
    }

    fn array(&mut self) -> Cell {
        self.at += 1;
        let mut items = Vec::new();
        if self.take("]") {
            return Ok(Value::List(items.into()));
        }
        loop {
            items.push(Ok(self.value()?));
            if self.take("]") {
                return Ok(Value::List(items.into()));
            }
            if !self.take(",") {
                return Err(self.wrong());
            }
        }
    }

    fn object(&mut self) -> Cell {
        self.at += 1;
        let mut fields: Vec<(Arc<str>, Cell)> = Vec::new();
        let mut index: HashMap<Arc<str>, usize> = HashMap::new();
        if !self.take("}") {
            loop {
                self.space();
                if !self.text[self.at..].starts_with('"') {
                    return Err(self.wrong());
                }
                let name: Arc<str> = self.string()?.into();
                if !self.take(":") {
                    return Err(self.wrong());
                }
                let value = Ok(self.value()?);
                // При повторе имени действует последнее значение.
                match index.get(&name) {
                    Some(at) => fields[*at].1 = value,
                    None => {
                        index.insert(name.clone(), fields.len());
                        fields.push((name, value));
                    }
                }
                if self.take("}") {
                    break;
                }
                if !self.take(",") {
                    return Err(self.wrong());
                }
            }
        }
        let (names, cells): (Vec<_>, Vec<_>) = fields.into_iter().unzip();
        Ok(Value::Record(Record {
            names: Names::new(names)?,
            cells: cells.into(),
        }))
    }

    fn string(&mut self) -> Result<String, Fault> {
        self.at += 1;
        let mut output = String::new();
        loop {
            let rest = &self.text[self.at..];
            let length = rest.find(['"', '\\']).ok_or_else(|| self.wrong())?;
            output.push_str(&rest[..length]);
            self.at += length + 1;
            if rest[length..].starts_with('"') {
                return Ok(output);
            }
            let escape = self.text[self.at..].chars().next();
            self.at += escape.map_or(0, char::len_utf8);
            output.push(match escape {
                Some(letter @ ('"' | '\\' | '/')) => letter,
                Some('b') => '\u{8}',
                Some('f') => '\u{c}',
                Some('n') => '\n',
                Some('r') => '\r',
                Some('t') => '\t',
                Some('u') => self.unicode()?,
                _ => return Err(self.wrong()),
            });
        }
    }

    fn unit(&mut self) -> Result<u32, Fault> {
        let digits = self.text.get(self.at..self.at + 4);
        let unit = digits
            .and_then(|own| u32::from_str_radix(own, 16).ok())
            .ok_or_else(|| self.wrong())?;
        self.at += 4;
        Ok(unit)
    }

    fn unicode(&mut self) -> Result<char, Fault> {
        let first = self.unit()?;
        if !(0xD800..0xDC00).contains(&first) {
            return Ok(char::from_u32(first).unwrap_or(char::REPLACEMENT_CHARACTER));
        }
        if !self.text[self.at..].starts_with("\\u") {
            return Ok(char::REPLACEMENT_CHARACTER);
        }
        self.at += 2;
        let second = self.unit()?;
        let code = 0x10000 + ((first - 0xD800) << 10) + second.wrapping_sub(0xDC00);
        Ok(char::from_u32(code).unwrap_or(char::REPLACEMENT_CHARACTER))
    }
}

pub(super) fn write(value: &Value, output: &mut String) -> Result<(), Fault> {
    match value {
        Value::Null => output.push_str("null"),
        Value::Logical(value) => output.push_str(if *value { "true" } else { "false" }),
        Value::Number(number) if number.is_finite() => {
            output.push_str(&crate::number::number_text(*number));
        }
        Value::Number(_) => output.push_str("null"),
        Value::Text(text) => quote(text, output),
        Value::List(items) => {
            output.push('[');
            for (at, item) in items.iter().enumerate() {
                if at > 0 {
                    output.push(',');
                }
                write(&item.clone()?, output)?;
            }
            output.push(']');
        }
        Value::Record(record) => {
            output.push('{');
            for (at, (name, cell)) in record.fields().enumerate() {
                if at > 0 {
                    output.push(',');
                }
                quote(name, output);
                output.push(':');
                write(&cell.clone()?, output)?;
            }
            output.push('}');
        }
        Value::Table(table) => {
            let rows = Value::list(table.rows.iter().map(|row| table.record(row)));
            write(&rows, output)?;
        }
        Value::Date(day) => {
            let (year, month, day) = moment::civil(*day);
            output.push_str(&format!("\"{year:04}-{month:02}-{day:02}\""));
        }
        Value::DateTime(ticks) | Value::DateTimeZone(ticks, _) => {
            let (day, time) = moment::split_moment(*ticks);
            let (year, month, day) = moment::civil(day);
            let (hour, minute, second, rest) = moment::split_time(time);
            output.push_str(&format!(
                "\"{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}"
            ));
            if rest > 0 {
                output.push_str(format!(".{rest:07}").trim_end_matches('0'));
            }
            if let Value::DateTimeZone(_, offset) = value {
                let sign = if *offset < 0 { '-' } else { '+' };
                let size = offset.abs();
                output.push_str(&format!("{sign}{:02}:{:02}", size / 60, size % 60));
            }
            output.push('"');
        }
        other => {
            let culture = crate::culture::Culture::find("en-US")?;
            quote(&super::convert::to_text(other, culture)?, output);
        }
    }
    Ok(())
}

fn quote(text: &str, output: &mut String) {
    output.push('"');
    for letter in text.chars() {
        match letter {
            '"' => output.push_str("\\\""),
            '\\' => output.push_str("\\\\"),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            _ if letter < ' ' => output.push_str(&format!("\\u{:04x}", u32::from(letter))),
            _ => output.push(letter),
        }
    }
    output.push('"');
}
