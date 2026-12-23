//! Адрес службы, который ввёл пользователь.

use std::net::IpAddr;

use ro_ai_context::ProviderError;
use ureq::http::Uri;

/// Проверенный адрес без завершающей косой черты.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Address {
    base: String,
    host: String,
    is_local: bool,
    is_secure: bool,
}

impl Address {
    /// Разбирает адрес. Схему можно не писать: для этого компьютера
    /// подразумевается http, для остальных https.
    pub fn parse(text: &str) -> Result<Self, ProviderError> {
        let text = text.trim();
        let invalid = || ProviderError::InvalidAddress(text.to_owned());
        let full = match text.contains("://") {
            true => text.to_owned(),
            false => {
                let guess = Self::parse(&format!("http://{text}")).map_err(|_| invalid())?;
                let scheme = if guess.is_local { "http" } else { "https" };
                format!("{scheme}://{text}")
            }
        };
        let uri: Uri = full.parse().map_err(|_| invalid())?;
        let scheme = uri.scheme_str().unwrap_or_default().to_ascii_lowercase();
        let authority = uri.authority().ok_or_else(invalid)?;
        // Имя и пароль внутри адреса попали бы в настройки и на экран.
        let is_plain = matches!(scheme.as_str(), "http" | "https")
            && !authority.as_str().contains('@')
            && uri.query().is_none()
            && !authority.host().is_empty();
        if !is_plain {
            return Err(invalid());
        }
        let mut name = authority.host().to_ascii_lowercase();
        // Файл hosts может направить localhost куда угодно, число — нет.
        if name == "localhost" {
            name = "127.0.0.1".to_owned();
        }
        let is_local = name
            .trim_matches(['[', ']'])
            .parse::<IpAddr>()
            .is_ok_and(|address| address.is_loopback());
        let host = match uri.port_u16() {
            Some(port) => format!("{name}:{port}"),
            None => name,
        };
        Ok(Self {
            base: format!("{scheme}://{host}{}", uri.path().trim_end_matches('/')),
            host,
            is_local,
            is_secure: scheme == "https",
        })
    }

    /// Имя и порт для показа адресата.
    pub fn host(&self) -> &str {
        &self.host
    }

    /// Служба работает на этом же компьютере.
    pub fn is_local(&self) -> bool {
        self.is_local
    }

    pub fn is_secure(&self) -> bool {
        self.is_secure
    }

    /// Есть ли в адресе путь.
    pub fn has_path(&self) -> bool {
        !self.base.ends_with(&self.host)
    }

    /// Продолжает адрес путём, который начинается с косой черты.
    pub fn join(mut self, path: &str) -> Self {
        self.base.push_str(path);
        self
    }

    pub(crate) fn with(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_and_external_addresses_are_told_apart() {
        for (text, base, is_local) in [
            ("localhost:11434", "http://127.0.0.1:11434", true),
            (
                "http://LOCALHOST:8080/v1/",
                "http://127.0.0.1:8080/v1",
                true,
            ),
            ("[::1]:1234", "http://[::1]:1234", true),
            ("api.example.com", "https://api.example.com", false),
            ("https://example.com/api", "https://example.com/api", false),
            ("http://10.0.0.5:80", "http://10.0.0.5:80", false),
            // Имя лишь похоже на местное.
            (
                "localhost.example.com",
                "https://localhost.example.com",
                false,
            ),
            (
                "127.0.0.1.example.com",
                "https://127.0.0.1.example.com",
                false,
            ),
        ] {
            let address = Address::parse(text).unwrap();
            assert_eq!(
                (address.with(""), address.is_local()),
                (base.into(), is_local)
            );
        }
        for text in [
            "",
            "   ",
            "ftp://example.com",
            "https://",
            "https://key@example.com",
            "http://127.0.0.1@example.com",
            "https://example.com/?key=1",
            "https://exa mple.com",
        ] {
            assert!(Address::parse(text).is_err(), "{text}");
        }
        assert!(Address::parse("localhost:1/v1").unwrap().has_path());
        assert!(!Address::parse("localhost:1/").unwrap().has_path());
    }
}
