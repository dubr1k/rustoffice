//! Разбор адреса без обращений в сеть. Профиль доверяют только ведущим.
use std::fmt::{self, Write};
use std::net::{Ipv4Addr, SocketAddr};

const PREFIX: &str = "rustoffice-relay://";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoint(String);

impl Endpoint {
    /// DNS в ASCII, IPv4 или IPv6 в скобках. Порт указывается явно.
    pub fn new(address: &str) -> Option<Self> {
        let (name, port) = address.rsplit_once(':')?;
        if !port.bytes().all(|b| b.is_ascii_digit())
            || port.len() > 5
            || port.parse::<u16>().ok()? == 0
        {
            return None;
        }
        if let Ok(socket) = address.parse::<SocketAddr>() {
            if name.contains('%') {
                return None;
            }
            let ip = socket.ip().to_canonical();
            if ip.is_unspecified() || ip.is_multicast() || ip == Ipv4Addr::BROADCAST {
                return None;
            }
        } else if name.len() > 253
            || name.bytes().all(|b| b.is_ascii_digit() || b == b'.')
            || !name.split('.').all(|label| {
                (1..=63).contains(&label.len())
                    && !label.starts_with('-')
                    && !label.ends_with('-')
                    && label
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            })
        {
            return None;
        }
        Some(Self(address.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct RelayProfile {
    pub(crate) endpoint: Endpoint,
    key: [u8; 32],
}

impl fmt::Debug for RelayProfile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("RelayProfile")
            .field(&self.endpoint())
            .finish()
    }
}

impl RelayProfile {
    pub fn new(address: &str, key: [u8; 32]) -> Option<Self> {
        Some(Self {
            endpoint: Endpoint::new(address)?,
            key,
        })
    }

    pub fn endpoint(&self) -> &str {
        self.endpoint.as_str()
    }

    pub fn key(&self) -> &[u8; 32] {
        &self.key
    }

    /// Экспорт для администратора. В приглашениях этого ключа нет.
    pub fn code(&self) -> String {
        let mut code = format!("{PREFIX}{}#", self.endpoint());
        for byte in self.key {
            let _ = write!(code, "{byte:02x}");
        }
        code
    }

    pub fn read(code: &str) -> Option<Self> {
        if code.len() > 512 {
            return None;
        }
        let (address, digits) = code.trim().strip_prefix(PREFIX)?.split_once('#')?;
        if digits.len() != 64 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let mut key = [0; 32];
        for (i, byte) in key.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&digits[2 * i..2 * i + 2], 16).ok()?;
        }
        Self::new(address, key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_complete_private_profile_can_be_imported() {
        for address in ["office.example:7443", "127.0.0.1:42", "[::1]:7443"] {
            let profile = RelayProfile::new(address, [5; 32]).unwrap();
            let code = profile.code();
            assert_eq!(
                RelayProfile::read(&format!(" {code}\n")),
                Some(profile.clone())
            );
            assert!(!format!("{profile:?}").contains("050505"));
            assert!(RelayProfile::read(&code[..code.len() - 1]).is_none());
            assert!(RelayProfile::read(&format!("{code}0")).is_none());
            assert!(RelayProfile::read(&code.replace("05", "+5")).is_none());
            assert!(RelayProfile::read(&code.replace("05", "Ж")).is_none());
        }
    }

    #[test]
    fn rejects_missing_or_ambiguous_destinations_before_dns() {
        for address in [
            "",
            "a",
            "a:0",
            "a:-1",
            "a:+1",
            "a:65536",
            "host:80/path",
            "user@host:80",
            "0.0.0.0:80",
            "[::]:80",
            "224.1.1.1:80",
            "255.255.255.255:80",
            "999.1.2.3:42",
            "-a:80",
            ".a:80",
            "a..b:80",
            "a b:80",
            "a\n:80",
            "::1:80",
            "[localhost]:80",
            "host:80#secret",
            "a:80:80",
            "a.рф:80",
        ] {
            assert!(Endpoint::new(address).is_none(), "{address:?}");
        }
    }
}
