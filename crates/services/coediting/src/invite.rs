//! Приглашение: строка, по которой участник находит ведущего.

use std::fmt;

const PREFIX: &str = "rustoffice-";
const FORMAT: u8 = 1;
/// Длина имени компьютера в DNS.
const MAX_HOST: usize = 253;

/// Приглашение с одним из прав. Кто его получил, тот может попроситься в
/// документ, поэтому передавать его нужно так же осторожно, как пароль.
#[derive(Clone, PartialEq, Eq)]
pub struct Invite {
    /// Адрес или имя компьютера ведущего.
    pub host: String,
    pub port: u16,
    /// Какое из приглашений ведущего. Идёт по сети открыто.
    pub(crate) id: [u8; 8],
    pub(crate) secret: [u8; 32],
    /// Открытый ключ ведущего.
    pub(crate) key: [u8; 32],
}

/// Секрет не попадает в сообщения об ошибках.
impl fmt::Debug for Invite {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Invite({}:{})", self.host, self.port)
    }
}

impl Invite {
    /// Строка для пересылки.
    pub fn code(&self) -> String {
        let mut bytes = vec![FORMAT];
        bytes.extend(self.id);
        bytes.extend(self.secret);
        bytes.extend(self.key);
        bytes.extend(self.port.to_be_bytes());
        let host = self.host.as_bytes();
        let host = &host[..host.len().min(MAX_HOST)];
        bytes.push(u8::try_from(host.len()).unwrap_or(0));
        bytes.extend(host);
        let digits = bytes.iter().map(|byte| format!("{byte:02x}"));
        PREFIX
            .chars()
            .chain(digits.collect::<String>().chars())
            .collect()
    }

    /// Читает строку. Пробелы и переносы, которые добавила почта, не мешают.
    pub fn read(code: &str) -> Option<Self> {
        if code.len() > 4096 {
            return None;
        }
        let code: String = code.chars().filter(|sign| !sign.is_whitespace()).collect();
        let digits = code.strip_prefix(PREFIX)?;
        if !digits.is_ascii() || !digits.len().is_multiple_of(2) {
            return None;
        }
        let pairs = (0..digits.len()).step_by(2);
        let bytes: Option<Vec<u8>> = pairs
            .map(|at| u8::from_str_radix(&digits[at..at + 2], 16).ok())
            .collect();
        let bytes = bytes?;
        let (format, rest) = bytes.split_first()?;
        if *format != FORMAT {
            return None;
        }
        let (id, rest) = rest.split_first_chunk()?;
        let (secret, rest) = rest.split_first_chunk()?;
        let (key, rest) = rest.split_first_chunk()?;
        let (port, rest) = rest.split_first_chunk()?;
        let (length, host) = rest.split_first()?;
        let host = std::str::from_utf8(host).ok()?;
        if host.is_empty() || host.len() != usize::from(*length) {
            return None;
        }
        Some(Self {
            host: host.to_owned(),
            port: u16::from_be_bytes(*port),
            id: *id,
            secret: *secret,
            key: *key,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_survives_mail_and_reveals_a_cut() {
        let invite = Invite {
            host: "192.0.2.7".to_owned(),
            port: 40_123,
            id: [1; 8],
            secret: [2; 32],
            key: [3; 32],
        };
        let code = invite.code();
        let (first, second) = code.split_at(70);
        assert_eq!(
            Invite::read(&format!(" {first}\r\n{second} ")),
            Some(invite)
        );
        assert_eq!(Invite::read(&code[..code.len() - 2]), None);
        assert_eq!(Invite::read("rustoffice-ы"), None);
    }
}
