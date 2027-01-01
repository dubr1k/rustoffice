//! Единственный закрытый файл службы содержит два поля в фиксированном
//! порядке. Адрес приглашения может отличаться от адреса прослушивания.

use std::io;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};

use ro_relay::RelayProfile;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    pub listen: SocketAddr,
    pub profile: RelayProfile,
}

fn invalid_config() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid relay configuration")
}

fn parse_listen(value: &str) -> io::Result<SocketAddr> {
    value
        .parse::<SocketAddr>()
        .ok()
        .filter(|addr| addr.port() != 0 && !addr.ip().is_multicast())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "expected a listening IP:PORT"))
}

fn profile(public: &str, key: [u8; 32]) -> io::Result<RelayProfile> {
    RelayProfile::new(public, key).ok_or_else(invalid_public)
}

fn invalid_public() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, "expected a public HOST:PORT")
}

fn new_key() -> io::Result<[u8; 32]> {
    let mut key = [0; 32];
    getrandom::fill(&mut key).map_err(io::Error::other)?;
    Ok(key)
}

impl Config {
    pub fn new(public: &str, listen: Option<&str>) -> io::Result<Self> {
        let listen = match listen {
            Some(value) => parse_listen(value)?,
            None => {
                let port = public
                    .rsplit_once(':')
                    .and_then(|(_, port)| port.parse::<u16>().ok())
                    .ok_or_else(invalid_public)?;
                if public.starts_with('[') {
                    SocketAddr::from((Ipv6Addr::UNSPECIFIED, port))
                } else {
                    SocketAddr::from((Ipv4Addr::UNSPECIFIED, port))
                }
            }
        };
        Ok(Self {
            listen,
            profile: profile(public, new_key()?)?,
        })
    }

    /// Публичный порт может быть перенаправлен на другой локальный порт.
    /// При редактировании меняются только явно переданные поля.
    pub fn edited(&self, public: Option<&str>, listen: Option<&str>) -> io::Result<Self> {
        Ok(Self {
            listen: listen.map(parse_listen).transpose()?.unwrap_or(self.listen),
            profile: profile(
                public.unwrap_or(self.profile.endpoint()),
                *self.profile.key(),
            )?,
        })
    }

    pub fn rotated(&self) -> io::Result<Self> {
        Ok(Self {
            listen: self.listen,
            profile: profile(self.profile.endpoint(), new_key()?)?,
        })
    }

    pub(crate) fn parse(text: &str) -> io::Result<Self> {
        let mut lines = text.lines();
        let listen = lines.next().and_then(|line| line.strip_prefix("listen="));
        let listen =
            parse_listen(listen.ok_or_else(invalid_config)?).map_err(|_| invalid_config())?;
        let profile = lines
            .next()
            .and_then(|line| line.strip_prefix("profile="))
            .and_then(RelayProfile::read)
            .ok_or_else(invalid_config)?;
        if lines.next().is_some() {
            return Err(invalid_config());
        }
        Ok(Self { listen, profile })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editing_addresses_and_rotating_the_key_are_separate_operations() {
        let config = Config::new("office.example:7443", None).unwrap();
        assert_eq!(config.listen.to_string(), "0.0.0.0:7443");
        let ipv6 = Config::new("[::1]:7443", None).unwrap();
        assert_eq!(ipv6.listen.to_string(), "[::]:7443");
        let edited = config.edited(Some("new.example:443"), None).unwrap();
        assert_eq!(edited.listen, config.listen);
        assert_eq!(edited.profile.endpoint(), "new.example:443");
        assert!(edited.profile.key() == config.profile.key());
        let local = edited.edited(None, Some("[::1]:8431")).unwrap();
        assert_eq!(local.listen.to_string(), "[::1]:8431");
        assert_eq!(local.profile, edited.profile);
        let rotated = local.rotated().unwrap();
        assert_eq!(rotated.listen, local.listen);
        assert_eq!(rotated.profile.endpoint(), local.profile.endpoint());
        assert!(rotated.profile.key() != local.profile.key());
        assert!(
            !format!("{rotated:?}").contains(rotated.profile.code().split_once('#').unwrap().1)
        );
    }

    #[test]
    fn invalid_changes_are_rejected_before_save() {
        let config = Config::new("[::1]:80", Some("[::]:8080")).unwrap();
        for public in ["", "broken", "0.0.0.0:22", "example.org:0"] {
            assert!(config.edited(Some(public), None).is_err());
        }
        for listen in ["", "broken", "224.0.0.1:42", "127.0.0.1:0"] {
            assert!(config.edited(None, Some(listen)).is_err());
        }
    }
}
