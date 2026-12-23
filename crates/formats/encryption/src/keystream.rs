//! Старая защита двоичных документов: RC4 с MD5 из Office 97, RC4 через
//! CryptoAPI из Office 2002 и маска XOR.
//!
//! Эти способы давно ненадёжны и нужны только для чтения. Документ при этом
//! остаётся на месте: шифруются сами потоки, блоками со своими ключами.

use md5::{Digest, Md5};
use rc4::{KeyInit, Rc4, StreamCipher};

use crate::hash::Hash;
use crate::xor::{self, Mask};
use crate::{EncryptionError, Password, damaged};

const PLACE: &str = "EncryptionHeader";
/// Номер алгоритма RC4 в описании CryptoAPI.
const RC4: u32 = 0x6801;

/// Ключ открытого документа.
#[derive(Clone)]
pub struct Keystream(Kind);

#[derive(Clone)]
enum Kind {
    /// Первые пять байт хеша пароля.
    Office97([u8; 5]),
    /// Хеш пароля и длина ключа в байтах.
    CryptoApi(Vec<u8>, usize),
}

struct Fields<'a>(&'a [u8]);

impl<'a> Fields<'a> {
    fn take(&mut self, size: usize) -> Result<&'a [u8], EncryptionError> {
        let fault = || damaged(PLACE);
        let (taken, rest) = self.0.split_at_checked(size).ok_or_else(fault)?;
        self.0 = rest;
        Ok(taken)
    }

    fn short(&mut self) -> Result<u16, EncryptionError> {
        let bytes = self.take(2)?;
        Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
    }

    fn long(&mut self) -> Result<u32, EncryptionError> {
        let bytes = self.take(4)?;
        Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }
}

impl Keystream {
    /// Проверяет пароль по описанию шифра из файла.
    pub fn unlock(info: &[u8], password: &Password) -> Result<Self, EncryptionError> {
        let mut fields = Fields(info);
        let (major, minor) = (fields.short()?, fields.short()?);
        match (major, minor) {
            (1, 1) => Self::office97(fields, password),
            (2..=4, 2) => Self::crypto_api(fields, password),
            _ => Err(EncryptionError::Method(format!("{major}.{minor}"))),
        }
    }

    fn office97(mut fields: Fields, password: &Password) -> Result<Self, EncryptionError> {
        let salt = fields.take(16)?;
        let mut verifier = fields.take(32)?.to_vec();
        let start = Md5::digest(password.utf16());
        let mut hash = Md5::new();
        for _ in 0..16 {
            hash.update(&start[..5]);
            hash.update(salt);
        }
        let hash = hash.finalize();
        let own = Self(Kind::Office97([
            hash[0], hash[1], hash[2], hash[3], hash[4],
        ]));
        own.apply(0, &mut verifier);
        let (data, expected) = verifier.split_at(16);
        own.accepted(Md5::digest(data).as_slice() == expected)
    }

    fn crypto_api(mut fields: Fields, password: &Password) -> Result<Self, EncryptionError> {
        fields.take(4)?;
        let size = fields.long()?;
        let mut header = Fields(fields.take(size as usize)?);
        header.take(8)?;
        let method = header.long()?;
        if method != RC4 {
            return Err(EncryptionError::Method(format!("{method:#X}")));
        }
        header.take(4)?;
        // Нулевая длина означает сорок бит.
        let bits = match header.long()? {
            0 => 40,
            bits => bits,
        };
        if !(40..=128).contains(&bits) {
            return Err(damaged(PLACE));
        }
        if fields.long()? != 16 {
            return Err(damaged(PLACE));
        }
        let salt = fields.take(16)?;
        let mut verifier = fields.take(16)?.to_vec();
        fields.take(4)?;
        verifier.extend_from_slice(fields.take(20)?);
        let hash = Hash::Sha1.of(&[salt, &password.utf16()]);
        let own = Self(Kind::CryptoApi(hash, bits as usize / 8));
        own.apply(0, &mut verifier);
        let (data, expected) = verifier.split_at(16);
        own.accepted(Hash::Sha1.of(&[data]) == expected)
    }

    fn accepted(self, is_right: bool) -> Result<Self, EncryptionError> {
        if is_right {
            Ok(self)
        } else {
            Err(EncryptionError::WrongPassword)
        }
    }

    /// Расшифровывает или шифрует целый блок с этим номером.
    pub fn apply(&self, block: u32, data: &mut [u8]) {
        let block = block.to_le_bytes();
        let cipher = match &self.0 {
            Kind::Office97(start) => {
                let key = Md5::new().chain_update(start).chain_update(block);
                Rc4::new_from_slice(&key.finalize())
            }
            Kind::CryptoApi(start, length) => {
                let mut key = Hash::Sha1.of(&[start, &block]);
                key.truncate(*length);
                // Сорокабитный ключ дополнен нулями до обычного.
                if *length == 5 {
                    key.resize(16, 0);
                }
                Rc4::new_from_slice(&key)
            }
        };
        // Длина ключа проверена при разборе описания.
        if let Ok(mut cipher) = cipher {
            cipher.apply_keystream(data);
        }
    }

    /// Поток, разбитый на блоки по `size` байт.
    pub fn apply_all(&self, data: &mut [u8], size: usize) {
        for (block, part) in (0_u32..).zip(data.chunks_mut(size.max(1))) {
            self.apply(block, part);
        }
    }
}

/// Маска XOR для книги Excel. `key` и `verifier` записаны в файле.
pub fn unmask(key: u16, verifier: u16, password: &Password) -> Result<Mask, EncryptionError> {
    let password = xor::bytes(password.text());
    match (xor::key(&password), xor::verifier(&password)) == (key, verifier) {
        true => Ok(xor::mask(&password)),
        false => Err(EncryptionError::WrongPassword),
    }
}
