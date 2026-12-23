//! Хеши, которыми Office превращает пароль в ключ.

use hmac::{EagerHash, Hmac, KeyInit, Mac};
use sha1::Sha1;
use sha2::{Digest, Sha256, Sha384, Sha512};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hash {
    Sha1,
    Sha256,
    Sha384,
    Sha512,
}

/// Выполняет выражение с типом выбранного хеша.
macro_rules! with {
    ($hash:expr, $kind:ident => $body:expr) => {
        match $hash {
            Hash::Sha1 => {
                type $kind = Sha1;
                $body
            }
            Hash::Sha256 => {
                type $kind = Sha256;
                $body
            }
            Hash::Sha384 => {
                type $kind = Sha384;
                $body
            }
            Hash::Sha512 => {
                type $kind = Sha512;
                $body
            }
        }
    };
}

impl Hash {
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "SHA1" | "SHA-1" => Self::Sha1,
            "SHA256" | "SHA-256" => Self::Sha256,
            "SHA384" | "SHA-384" => Self::Sha384,
            "SHA512" | "SHA-512" => Self::Sha512,
            _ => return None,
        })
    }

    pub fn of(self, parts: &[&[u8]]) -> Vec<u8> {
        with!(self, Kind => digest::<Kind>(parts))
    }

    /// Хеш соли и пароля, повторённый `spins` раз с номером повтора впереди.
    pub fn spin(self, salt: &[u8], password: &[u8], spins: u32) -> Vec<u8> {
        with!(self, Kind => {
            let mut hash = Kind::new().chain_update(salt).chain_update(password).finalize();
            for turn in 0..spins {
                let next = Kind::new().chain_update(turn.to_le_bytes());
                hash = next.chain_update(hash).finalize();
            }
            hash.to_vec()
        })
    }

    /// Контрольная сумма с ключом.
    pub fn sign(self, key: &[u8], data: &[u8]) -> Option<Vec<u8>> {
        with!(self, Kind => sign::<Kind>(key, data))
    }
}

fn digest<D: Digest>(parts: &[&[u8]]) -> Vec<u8> {
    let mut digest = D::new();
    parts.iter().for_each(|part| digest.update(part));
    digest.finalize().to_vec()
}

fn sign<D: EagerHash>(key: &[u8], data: &[u8]) -> Option<Vec<u8>> {
    let mut mac = <Hmac<D> as KeyInit>::new_from_slice(key).ok()?;
    mac.update(data);
    Some(mac.finalize().into_bytes().to_vec())
}
