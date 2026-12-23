//! Обмен строками через стандартные потоки.

use std::io::{BufRead, Read, Write};
use std::sync::Mutex;

use serde_json::Value;

/// Запрос крупнее этого не бывает: файлы передаются путями.
const MAX_LINE: u64 = 64 << 20;

/// Единственный способ писать в stdout: каждое сообщение целиком и одной
/// строкой, даже если ответы готовят разные потоки.
pub struct Sender<W>(Mutex<W>);

impl<W: Write> Sender<W> {
    pub fn new(output: W) -> Self {
        Self(Mutex::new(output))
    }

    /// Клиент мог закрыть соединение. Тогда чтение тоже закончится.
    pub fn send(&self, message: &Value) {
        let line = message.to_string() + "\n";
        if let Ok(mut output) = self.0.lock() {
            let _ = output
                .write_all(line.as_bytes())
                .and_then(|()| output.flush());
        }
    }
}

/// Следующая непустая строка. `None` — клиент закончил работу. Слишком
/// длинная строка обрезается и дальше отклоняется как неразборчивая.
pub fn next_line(input: &mut impl BufRead) -> Option<Vec<u8>> {
    loop {
        let mut line = Vec::new();
        let read = input.by_ref().take(MAX_LINE).read_until(b'\n', &mut line);
        if read.ok()? == 0 {
            return None;
        }
        if line.len() as u64 == MAX_LINE && !line.ends_with(b"\n") {
            input.skip_until(b'\n').ok()?;
        }
        if !line.trim_ascii().is_empty() {
            return Some(line);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_are_split_and_blank_ones_skipped() {
        let mut input: &[u8] = b"{}\r\n\n  \n[1]";
        assert_eq!(next_line(&mut input).unwrap().trim_ascii(), b"{}");
        assert_eq!(next_line(&mut input).unwrap(), b"[1]");
        assert_eq!(next_line(&mut input), None);
    }

    #[test]
    fn message_takes_one_line() {
        let sender = Sender::new(Vec::new());
        sender.send(&serde_json::json!({"text": "a\nb"}));
        let output = sender.0.into_inner().unwrap();
        assert_eq!(output, b"{\"text\":\"a\\nb\"}\n");
    }
}
