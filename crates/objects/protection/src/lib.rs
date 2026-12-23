//! Пароль ограничения правки. Содержимое он не шифрует: файл хранит хеш,
//! по которому приложение решает, снимать ли ограничение.

mod key;

use sha1::Sha1;
use sha2::{Digest, Sha256, Sha384, Sha512};

pub use key::{short_key, word_key};

/// Сколько раз хеш считают повторно в новых файлах, как в Word и Excel.
const SPINS: u32 = 100_000;
/// Больше повторов в недоверенном файле не считаем.
const MAX_SPINS: u32 = 10_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Algorithm {
    Sha1,
    Sha256,
    Sha384,
    Sha512,
    /// Шестнадцать бит, как в Excel до 2013 года. Подходит и чужой пароль.
    Short,
    /// Способ, который приложение не считает, например MD5 или чужой модуль.
    Unknown,
}

const NAMES: [(Algorithm, u32, &str); 4] = [
    (Algorithm::Sha1, 4, "SHA-1"),
    (Algorithm::Sha256, 12, "SHA-256"),
    (Algorithm::Sha384, 13, "SHA-384"),
    (Algorithm::Sha512, 14, "SHA-512"),
];

impl Algorithm {
    /// Номер алгоритма в атрибуте `cryptAlgorithmSid`.
    pub fn from_sid(sid: u32) -> Self {
        let known = NAMES.iter().find(|(_, number, _)| *number == sid);
        known.map_or(Self::Unknown, |(kind, ..)| *kind)
    }

    pub fn sid(self) -> Option<u32> {
        let known = NAMES.iter().find(|(kind, ..)| *kind == self);
        known.map(|(_, sid, _)| *sid)
    }

    /// Имя из атрибута `algorithmName`. Встречается и запись без дефиса.
    pub fn from_name(name: &str) -> Self {
        let plain = |text: &str| text.replace('-', "").to_ascii_uppercase();
        let known = NAMES.iter().find(|(.., own)| plain(own) == plain(name));
        known.map_or(Self::Unknown, |(kind, ..)| *kind)
    }

    pub fn name(self) -> Option<&'static str> {
        let known = NAMES.iter().find(|(kind, ..)| *kind == self);
        known.map(|(.., name)| *name)
    }

    fn hash(self, salt: &[u8], password: &str, spins: u32) -> Option<Vec<u8>> {
        let password: Vec<u8> = password
            .encode_utf16()
            .flat_map(|unit| unit.to_le_bytes())
            .collect();
        Some(match self {
            Self::Sha1 => spin::<Sha1>(salt, &password, spins),
            Self::Sha256 => spin::<Sha256>(salt, &password, spins),
            Self::Sha384 => spin::<Sha384>(salt, &password, spins),
            Self::Sha512 => spin::<Sha512>(salt, &password, spins),
            Self::Short | Self::Unknown => return None,
        })
    }
}

fn spin<D: Digest>(salt: &[u8], password: &[u8], spins: u32) -> Vec<u8> {
    let first = D::new().chain_update(salt).chain_update(password);
    let mut hash = first.finalize();
    for turn in 0..spins {
        let next = D::new().chain_update(&hash);
        hash = next.chain_update(turn.to_le_bytes()).finalize();
    }
    hash.to_vec()
}

/// Чей это пароль. Word сначала превращает его в старый короткий ключ.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Owner {
    Word,
    Excel,
}

/// Хеш пароля из файла.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Lock {
    pub owner: Owner,
    pub algorithm: Algorithm,
    pub spins: u32,
    pub salt: Vec<u8>,
    pub hash: Vec<u8>,
}

impl Lock {
    /// Новый пароль. Соль должна быть случайной.
    pub fn new(owner: Owner, password: &str, salt: &[u8]) -> Self {
        let algorithm = Algorithm::Sha512;
        let hash = match owner {
            Owner::Word => algorithm.hash(salt, &word_key(password), SPINS),
            Owner::Excel => algorithm.hash(salt, password, SPINS),
        };
        Self {
            owner,
            algorithm,
            spins: SPINS,
            salt: salt.to_vec(),
            hash: hash.unwrap_or_default(),
        }
    }

    /// Подходит ли пароль. `None` — проверить его нельзя: алгоритм незнаком
    /// или файл требует слишком долгого счёта.
    pub fn accepts(&self, password: &str) -> Option<bool> {
        if self.spins > MAX_SPINS || self.hash.is_empty() {
            return None;
        }
        if self.algorithm == Algorithm::Short {
            return Some(short_key(password).to_be_bytes() == self.hash.as_slice());
        }
        let is_same = |text: &str| {
            let hash = self.algorithm.hash(&self.salt, text, self.spins)?;
            Some(hash == self.hash)
        };
        // Другие программы пишут в DOCX и хеш самого пароля.
        if self.owner == Owner::Word && is_same(&word_key(password))? {
            return Some(true);
        }
        is_same(password)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_same_password_fits() {
        for owner in [Owner::Word, Owner::Excel] {
            let lock = Lock::new(owner, "Пароль 1", &[7; 16]);
            assert_eq!(lock.hash.len(), 64);
            assert_eq!(lock.accepts("Пароль 1"), Some(true));
            assert_eq!(lock.accepts("пароль 1"), Some(false));
        }
    }

    #[test]
    fn the_short_key_of_old_books_is_checked() {
        let lock = Lock {
            owner: Owner::Excel,
            algorithm: Algorithm::Short,
            spins: 0,
            salt: Vec::new(),
            hash: short_key("test").to_be_bytes().to_vec(),
        };
        // Значение из описания формата OpenOffice для пароля «test».
        assert_eq!(short_key("test"), 0xCBEB);
        assert_eq!(lock.accepts("test"), Some(true));
        assert_eq!(lock.accepts("Test"), Some(false));
    }

    #[test]
    fn unknown_or_endless_hash_is_not_checked() {
        let mut lock = Lock::new(Owner::Excel, "a", &[1; 16]);
        lock.spins = u32::MAX;
        assert_eq!(lock.accepts("a"), None);
        lock.spins = 1;
        lock.algorithm = Algorithm::from_name("MD5");
        assert_eq!(lock.accepts("a"), None);
        assert_eq!(Algorithm::from_name("SHA512"), Algorithm::Sha512);
    }
}
