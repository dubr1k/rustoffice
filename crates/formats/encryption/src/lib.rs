//! Документы Office с паролем (MS-OFFCRYPTO). Пакет ZIP документа OOXML зашифрован целиком и
//! лежит в составном файле OLE рядом с описанием шифра.
//!
//! Читаются оба способа Office: «стандартный» 2007 года и «гибкий» с 2010.
//! Записывается гибкий с AES-256 и SHA-512, как в нынешних версиях.
//!
//! Двоичные документы Office 97–2003 шифруются на месте, их ключи описаны в
//! [`Keystream`] и [`Mask`]. Такая защита только читается.

mod agile;
mod cipher;
mod error;
mod hash;
mod keystream;
mod password;
mod spaces;
mod standard;
mod xor;

use ro_codecs::{CodecError, Limits};
use ro_compound::Storage;

pub use error::EncryptionError;
pub use keystream::{Keystream, unmask};
pub use password::Password;
pub use xor::Mask;

/// Поток с описанием шифра.
const INFO: &str = "EncryptionInfo";
/// Поток с зашифрованным пакетом.
const PACKAGE: &str = "EncryptedPackage";

/// Заполняет байты случайными числами системы. `false` — система их не дала.
pub type Random<'a> = &'a mut dyn FnMut(&mut [u8]) -> bool;

/// Лежит ли в составном файле документ с паролем.
pub fn is_encrypted(root: &Storage) -> bool {
    root.stream(INFO).is_some() && root.stream(PACKAGE).is_some()
}

/// Расшифровывает пакет.
pub fn unlock(root: &Storage, password: &Password) -> Result<Vec<u8>, EncryptionError> {
    let info = root.stream(INFO).ok_or_else(|| damaged(INFO))?;
    let package = root.stream(PACKAGE).ok_or_else(|| damaged(PACKAGE))?;
    let (version, body) = info.split_at_checked(8).ok_or_else(|| damaged(INFO))?;
    let major = u16::from_le_bytes([version[0], version[1]]);
    let minor = u16::from_le_bytes([version[2], version[3]]);
    match (major, minor) {
        (4, 4) => agile::unlock(body, package, password),
        (2..=4, 2) => standard::unlock(body, package, password),
        _ => Err(EncryptionError::Method(format!("{major}.{minor}"))),
    }
}

/// Шифрует пакет и сверяет, что тем же паролем получается то же самое.
pub fn lock(
    package: &[u8],
    password: &Password,
    limits: &Limits,
    random: Random<'_>,
) -> Result<Vec<u8>, EncryptionError> {
    let (info, encrypted) = agile::lock(package, password, random)?;
    let mut root = Storage::default();
    spaces::describe(&mut root);
    root.set_stream(INFO, info);
    root.set_stream(PACKAGE, encrypted);
    let bytes = ro_compound::write(&root, limits)?;
    let again = unlock(&ro_compound::open(&bytes, limits)?, password)?;
    match again == package {
        true => Ok(bytes),
        false => Err(EncryptionError::Unverified),
    }
}

/// Отрезает размер, записанный перед данными, и сверяет его с их длиной.
fn sized(package: &[u8]) -> Result<(usize, &[u8]), EncryptionError> {
    let (size, data) = package
        .split_first_chunk::<8>()
        .ok_or_else(|| damaged(PACKAGE))?;
    let size = usize::try_from(u64::from_le_bytes(*size)).ok();
    match size.filter(|size| *size <= data.len()) {
        Some(size) => Ok((size, data)),
        None => Err(damaged(PACKAGE)),
    }
}

fn damaged(place: &str) -> EncryptionError {
    CodecError::malformed(place, "unexpected structure").into()
}
