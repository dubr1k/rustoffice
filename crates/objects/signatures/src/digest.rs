//! Хеши, которыми подписывают документы.

use sha1::Sha1;
use sha2::{Digest as _, Sha256, Sha384, Sha512};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Digest {
    Sha1,
    Sha256,
    Sha384,
    Sha512,
}

impl Digest {
    /// По содержимому записи OID.
    pub fn by_oid(oid: &[u8]) -> Option<Self> {
        const SHA2: [u8; 8] = [0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02];
        if oid == [0x2B, 0x0E, 0x03, 0x02, 0x1A] {
            return Some(Self::Sha1);
        }
        match oid.strip_prefix(&SHA2)? {
            [1] => Some(Self::Sha256),
            [2] => Some(Self::Sha384),
            [3] => Some(Self::Sha512),
            _ => None,
        }
    }

    pub fn of(self, parts: &[&[u8]]) -> Vec<u8> {
        macro_rules! hash {
            ($kind:ty) => {{
                let mut hasher = <$kind>::new();
                parts.iter().for_each(|part| hasher.update(part));
                hasher.finalize().to_vec()
            }};
        }
        match self {
            Self::Sha1 => hash!(Sha1),
            Self::Sha256 => hash!(Sha256),
            Self::Sha384 => hash!(Sha384),
            Self::Sha512 => hash!(Sha512),
        }
    }
}
