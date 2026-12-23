//! «Стандартное» шифрование Office 2007: AES независимыми блоками и SHA-1.

use crate::hash::Hash;
use crate::{EncryptionError, INFO, Password, cipher, damaged, sized};

const SPINS: u32 = 50_000;
/// AES с ключом 128, 192 и 256 бит.
const AES: [(u32, usize); 3] = [(0x660E, 16), (0x660F, 24), (0x6610, 32)];

/// Последовательное чтение полей.
struct Fields<'a>(&'a [u8]);

impl<'a> Fields<'a> {
    fn take(&mut self, size: usize) -> Result<&'a [u8], EncryptionError> {
        let (taken, rest) = self.0.split_at_checked(size).ok_or_else(|| damaged(INFO))?;
        self.0 = rest;
        Ok(taken)
    }

    fn number(&mut self) -> Result<u32, EncryptionError> {
        let bytes = self.take(4)?;
        Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }
}

pub fn unlock(
    info: &[u8],
    package: &[u8],
    password: &Password,
) -> Result<Vec<u8>, EncryptionError> {
    let mut fields = Fields(info);
    let size = fields.number()?;
    let mut header = Fields(fields.take(size as usize)?);
    // Признаки и лишний размер на расшифровку не влияют.
    header.take(8)?;
    let method = header.number()?;
    let Some((_, length)) = AES.iter().find(|(id, _)| *id == method) else {
        return Err(EncryptionError::Method(format!("{method:#X}")));
    };
    let salt_size = fields.number()?;
    if salt_size > 64 {
        return Err(damaged(INFO));
    }
    let salt = fields.take(salt_size as usize)?;
    let mut verifier = fields.take(cipher::BLOCK)?.to_vec();
    let hash_size = fields.number()? as usize;
    let mut expected = fields.take(2 * cipher::BLOCK)?.to_vec();
    let key = key(salt, password, *length);
    let fault = || damaged(INFO);
    cipher::decrypt_plain(&key, &mut verifier).ok_or_else(fault)?;
    cipher::decrypt_plain(&key, &mut expected).ok_or_else(fault)?;
    let actual = Hash::Sha1.of(&[&verifier]);
    if hash_size != actual.len() || !expected.starts_with(&actual) {
        return Err(EncryptionError::WrongPassword);
    }
    let (size, data) = sized(package)?;
    let mut data = data[..data.len() / cipher::BLOCK * cipher::BLOCK].to_vec();
    if size > data.len() {
        return Err(damaged(crate::PACKAGE));
    }
    cipher::decrypt_plain(&key, &mut data).ok_or_else(fault)?;
    data.truncate(size);
    Ok(data)
}

fn key(salt: &[u8], password: &Password, length: usize) -> Vec<u8> {
    let hash = Hash::Sha1.spin(salt, &password.utf16(), SPINS);
    let hash = Hash::Sha1.of(&[&hash, &0u32.to_le_bytes()]);
    let half = |filler: u8| {
        let mut block = [filler; 64];
        block
            .iter_mut()
            .zip(&hash)
            .for_each(|(byte, own)| *byte ^= own);
        Hash::Sha1.of(&[&block])
    };
    let mut key = half(0x36);
    key.extend(half(0x5C));
    key.truncate(length);
    key
}
