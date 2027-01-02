//! Один сеанс: вход, защита от записи, запрос и строки ответа.

use crate::auth::{Scram, md5_answer};
use crate::stream::Stream;
use crate::values::{Column, Kind};
use crate::{Answer, Failure, Limits, Login};

/// Служебные сообщения такими длинными не бывают.
const MAX_SERVICE: usize = 1 << 20;

/// Тело сообщения, которое читается по частям.
struct Body<'b>(&'b [u8]);

impl<'b> Body<'b> {
    fn take(&mut self, count: usize) -> Result<&'b [u8], Failure> {
        let (own, rest) = self.0.split_at_checked(count).ok_or(Failure::Protocol)?;
        self.0 = rest;
        Ok(own)
    }

    fn short(&mut self) -> Result<u16, Failure> {
        let own = self.take(2)?;
        Ok(u16::from_be_bytes([own[0], own[1]]))
    }

    fn long(&mut self) -> Result<u32, Failure> {
        let own = self.take(4)?;
        Ok(u32::from_be_bytes([own[0], own[1], own[2], own[3]]))
    }

    /// Строка до нулевого байта.
    fn line(&mut self) -> Result<String, Failure> {
        let end = self.0.iter().position(|own| *own == 0);
        let own = self.take(end.ok_or(Failure::Protocol)?)?;
        self.take(1)?;
        Ok(String::from_utf8_lossy(own).into_owned())
    }
}

fn message(output: &mut Vec<u8>, kind: u8, body: &[u8]) {
    output.push(kind);
    // Длиннее 2 ГиБ запросов не бывает: их текст ограничен книгой.
    output.extend((body.len() as u32 + 4).to_be_bytes());
    output.extend_from_slice(body);
}

fn failure(body: &[u8]) -> Failure {
    let mut body = Body(body);
    let (mut code, mut text) = (String::new(), String::new());
    while let Ok(&[kind]) = body.take(1)
        && kind != 0
    {
        let Ok(line) = body.line() else { break };
        match kind {
            b'C' => code = line,
            b'M' => text = line,
            _ => {}
        }
    }
    // Класс 28 — отказ во входе.
    if code.starts_with("28") {
        return Failure::Refused(text);
    }
    Failure::Server(code, text)
}

/// Начинается ли инструкция с чтения. `COPY … TO PROGRAM` запускает команды на
/// сервере даже в сеансе только для чтения.
fn is_select(sql: &str) -> bool {
    let mut rest = sql.trim_start();
    loop {
        rest = if let Some(line) = rest.strip_prefix("--") {
            line.split_once('\n').map_or("", |(_, rest)| rest)
        } else if let Some(text) = rest.strip_prefix("/*") {
            // Вложенный комментарий PostgreSQL закрыл бы позже, чем мы.
            match text.split_once("*/") {
                Some((inner, rest)) if !inner.contains("/*") => rest,
                _ => return false,
            }
        } else if let Some(rest) = rest.strip_prefix('(') {
            rest
        } else {
            break;
        };
        rest = rest.trim_start();
    }
    let end = rest
        .find(|own: char| !own.is_ascii_alphabetic())
        .unwrap_or(rest.len());
    ["select", "with", "values", "table", "show"]
        .iter()
        .any(|word| rest[..end].eq_ignore_ascii_case(word))
}

/// Выполняет одну выборку и закрывает сеанс.
pub fn read(
    login: &Login,
    sql: &str,
    limits: Limits,
    stop: &dyn Fn() -> bool,
) -> Result<Answer, Failure> {
    if !is_select(sql) || sql.contains('\0') {
        return Err(Failure::NotSelect);
    }
    if [&login.user, &login.database, &login.password]
        .iter()
        .any(|own| own.contains('\0'))
    {
        return Err(Failure::Protocol);
    }
    let mut stream = Stream::open(login, limits.seconds, stop)?;
    enter(&mut stream, login)?;
    let milliseconds = limits.seconds.saturating_mul(1_000).min(i32::MAX as u64);
    let guard = format!("BEGIN READ ONLY; SET LOCAL statement_timeout = {milliseconds}\0");
    let mut output = Vec::new();
    message(&mut output, b'Q', guard.as_bytes());
    stream.write(&output)?;
    settle(&mut stream)?;

    output.clear();
    // Расширенный протокол принимает ровно одну инструкцию.
    message(&mut output, b'P', format!("\0{sql}\0\0\0").as_bytes());
    message(&mut output, b'B', &[0; 8]);
    message(&mut output, b'D', b"P\0");
    message(&mut output, b'E', &[0; 5]);
    message(&mut output, b'S', &[]);
    stream.write(&output)?;
    let answer = rows(&mut stream, limits.bytes)?;
    output.clear();
    message(&mut output, b'X', &[]);
    let _ = stream.write(&output);
    Ok(answer)
}

fn enter(stream: &mut Stream<'_>, login: &Login) -> Result<(), Failure> {
    let mut body = 196_608u32.to_be_bytes().to_vec();
    for (name, value) in [
        ("user", login.user.as_str()),
        ("database", &login.database),
        ("client_encoding", "UTF8"),
        ("DateStyle", "ISO, YMD"),
        ("TimeZone", "UTC"),
        ("application_name", "RustOffice"),
    ] {
        body.extend_from_slice(name.as_bytes());
        body.push(0);
        body.extend_from_slice(value.as_bytes());
        body.push(0);
    }
    body.push(0);
    let mut output = (body.len() as u32 + 4).to_be_bytes().to_vec();
    output.extend(body);
    stream.write(&output)?;

    let mut scram: Option<Scram> = None;
    loop {
        let (kind, body) = stream.message(MAX_SERVICE)?;
        match kind {
            b'E' => return Err(failure(&body)),
            b'N' => continue,
            b'R' => {}
            _ => return Err(Failure::Protocol),
        }
        let mut body = Body(&body);
        let mut output = Vec::new();
        match body.long()? {
            0 => {
                // Сервер, начавший SCRAM, обязан и закончить его.
                if scram.is_some() {
                    return Err(Failure::Protocol);
                }
                return settle(stream);
            }
            3 if stream.is_private => {
                message(
                    &mut output,
                    b'p',
                    format!("{}\0", login.password).as_bytes(),
                );
            }
            3 => return Err(Failure::Plain),
            5 => {
                let answer = md5_answer(login, body.take(4)?);
                message(&mut output, b'p', format!("{answer}\0").as_bytes());
            }
            10 => {
                let mut is_known = false;
                while let Ok(name) = body.line() {
                    is_known |= name == "SCRAM-SHA-256";
                }
                if !is_known {
                    return Err(Failure::Protocol);
                }
                let own = Scram::new()?;
                let first = own.start();
                let mut answer = b"SCRAM-SHA-256\0".to_vec();
                answer.extend((first.len() as u32).to_be_bytes());
                answer.extend(first.as_bytes());
                message(&mut output, b'p', &answer);
                scram = Some(own);
            }
            11 => {
                let own = scram.as_mut().ok_or(Failure::Protocol)?;
                let server = std::str::from_utf8(body.0).map_err(|_| Failure::Protocol)?;
                let answer = own.answer(server, &login.password)?;
                message(&mut output, b'p', answer.as_bytes());
            }
            12 => {
                let own = scram.take().ok_or(Failure::Protocol)?;
                let server = std::str::from_utf8(body.0).map_err(|_| Failure::Protocol)?;
                own.check(server)?;
                continue;
            }
            // Kerberos, SSPI и другие способы входа.
            _ => {
                return Err(Failure::Refused(
                    "unsupported authentication method".to_owned(),
                ));
            }
        }
        stream.write(&output)?;
    }
}

/// Ждёт готовности сервера к следующему запросу.
fn settle(stream: &mut Stream<'_>) -> Result<(), Failure> {
    loop {
        let (kind, body) = stream.message(MAX_SERVICE)?;
        match kind {
            b'E' => return Err(failure(&body)),
            b'Z' => return Ok(()),
            _ => {}
        }
    }
}

fn rows(stream: &mut Stream<'_>, limit: usize) -> Result<Answer, Failure> {
    let mut columns: Vec<Column> = Vec::new();
    let mut rows = Vec::new();
    let mut left = limit;
    loop {
        let (kind, body) = stream.message(left.max(MAX_SERVICE))?;
        match kind {
            b'E' => return Err(failure(&body)),
            b'T' => {
                let mut body = Body(&body);
                for _ in 0..body.short()? {
                    let name = body.line()?;
                    body.take(6)?;
                    let oid = body.long()?;
                    body.take(8)?;
                    columns.push(Column {
                        name,
                        kind: Kind::of(oid),
                    });
                }
            }
            b'D' => {
                // Значение в памяти занимает больше, чем в сообщении.
                let size = body.len() + columns.len() * 32;
                left = left.checked_sub(size).ok_or(Failure::TooLarge)?;
                let mut body = Body(&body);
                if usize::from(body.short()?) != columns.len() {
                    return Err(Failure::Protocol);
                }
                let mut row = Vec::with_capacity(columns.len());
                for column in &columns {
                    let length = body.long()?;
                    row.push(if length == u32::MAX {
                        None
                    } else {
                        let own = body.take(length as usize)?;
                        let text = String::from_utf8_lossy(own);
                        Some(column.kind.read(&text))
                    });
                }
                rows.push(row);
            }
            b'Z' => return Ok(Answer { columns, rows }),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_reading_statements_are_accepted() {
        for sql in [
            "SELECT 1",
            " select * from t",
            "-- note\nWITH a AS (SELECT 1) TABLE a",
            "/* note */ (values (1))",
            "show server_version",
        ] {
            assert!(is_select(sql), "{sql}");
        }
        for sql in [
            "",
            "COPY (SELECT 1) TO PROGRAM 'id'",
            "DROP TABLE t",
            "/* /* */ select */ COPY t TO PROGRAM 'id'",
            "-- select",
            "selected",
            "DO $$ BEGIN END $$",
        ] {
            assert!(!is_select(sql), "{sql}");
        }
    }

    #[test]
    fn broken_messages_do_not_panic() {
        for body in [&b""[..], b"C", b"C2\0M", b"\0", &[255; 40]] {
            let _ = failure(body);
        }
    }
}
