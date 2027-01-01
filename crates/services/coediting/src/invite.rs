//! Приглашение гостя содержит адрес Relay и данные для входа в один документ.
//! Закрытый профиль создания комнат сюда никогда не попадает.

use std::fmt::{self, Write};

use ro_relay::Endpoint;

const PREFIX: &str = "rustoffice-join://";
const SIZE: usize = 32 + 8 + 32 + 32;

#[derive(Clone, PartialEq, Eq)]
pub struct Invite {
    pub(crate) relay: Endpoint,
    pub(crate) room: [u8; 32],
    pub(crate) id: [u8; 8],
    pub(crate) secret: [u8; 32],
    pub(crate) key: [u8; 32],
}

impl fmt::Debug for Invite {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Invite").field(&self.endpoint()).finish()
    }
}

impl Invite {
    pub fn endpoint(&self) -> &str {
        self.relay.as_str()
    }

    pub fn code(&self) -> String {
        let mut code = format!("{PREFIX}{}#", self.endpoint());
        for byte in self
            .room
            .iter()
            .chain(&self.id)
            .chain(&self.secret)
            .chain(&self.key)
        {
            let _ = write!(code, "{byte:02x}");
        }
        code
    }

    /// Пробелы и переносы из почты допустимы только внутри ключевых данных.
    pub fn read(code: &str) -> Option<Self> {
        if code.len() > 4096 {
            return None;
        }
        let (address, data) = code.trim().strip_prefix(PREFIX)?.split_once('#')?;
        let relay = Endpoint::new(address)?;
        let digits: String = data.chars().filter(|c| !c.is_whitespace()).collect();
        if digits.len() != 2 * SIZE || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let mut bytes = [0; SIZE];
        for (i, byte) in bytes.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&digits[2 * i..2 * i + 2], 16).ok()?;
        }
        let (room, rest) = bytes.split_first_chunk()?;
        let (id, rest) = rest.split_first_chunk()?;
        let (secret, key) = rest.split_first_chunk()?;
        Some(Self {
            relay,
            room: *room,
            id: *id,
            secret: *secret,
            key: key.try_into().ok()?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_survives_mail_and_reveals_a_cut() {
        let invite = Invite {
            relay: Endpoint::new("office.example:7443").unwrap(),
            room: [4; 32],
            id: [1; 8],
            secret: [2; 32],
            key: [3; 32],
        };
        let code = invite.code();
        let (first, second) = code.split_at(70);
        assert_eq!(
            Invite::read(&format!(" {first}\r\n{second} ")),
            Some(invite.clone())
        );
        assert!(!format!("{invite:?}").contains("020202"));
        for bad in [
            &code[..code.len() - 2],
            "rustoffice-ы",
            &code.replace("02", "+2"),
            &code.replace("02", "ы"),
            &code.replace("office.example", "0.0.0.0"),
        ] {
            assert!(Invite::read(bad).is_none());
        }
    }

    #[test]
    fn direct_connections_and_creation_profiles_are_never_joined() {
        // Полное старое приглашение с localhost, версия 1.
        let old = format!("rustoffice-01{}1d13093132372e302e302e31", "00".repeat(72));
        assert!(Invite::read(&old).is_none());
        let profile = crate::RelayProfile::new("localhost:7443", [7; 32]).unwrap();
        assert!(Invite::read(&profile.code()).is_none());
    }
}
