//! Книга с паролем: записи расшифровываются на месте.

use ro_codecs::bytes::Bytes;
use ro_encryption::{EncryptionError, Keystream, Mask, Password, unmask};

use crate::record::Records;
use crate::{XlsError, ids};

/// Ключ меняется через каждый килобайт потока.
const BLOCK: usize = 1024;
/// Записи, которые остаются открытыми, кроме начала листа и самого описания
/// защиты: сведения об общем доступе и язык панелей.
const OPEN: [u16; 7] = [
    ids::BOF,
    ids::FILE_PASS,
    0x0194,
    0x0195,
    0x00E1,
    0x0196,
    0x0138,
];

enum Key {
    Stream(Keystream),
    Mask(Mask),
}

/// Расшифрованный поток и подошедший пароль, если его ввёл человек.
type Revealed = (Vec<u8>, Option<Password>);

/// Расшифровывает поток. `None` — защиты нет.
pub(crate) fn unlock(stream: &[u8], passwords: &[Password]) -> Result<Option<Revealed>, XlsError> {
    let mut records = Records::new(stream, 0).take_while(|record| record.id != ids::EOF);
    let Some(info) = records.find(|record| record.id == ids::FILE_PASS) else {
        return Ok(None);
    };
    // Этим паролем Excel защищает книги, которые открываются без вопроса.
    let default = Password::of_excel();
    let known = [(&default, true)].into_iter();
    for (password, is_default) in known.chain(passwords.iter().map(|own| (own, false))) {
        match key(info.input(), password) {
            Ok(key) => {
                let password = (!is_default).then(|| password.clone());
                return Ok(Some((reveal(stream, &key), password)));
            }
            Err(EncryptionError::WrongPassword) => {}
            Err(error) => return Err(XlsError::Encryption(error)),
        }
    }
    Err(XlsError::Locked)
}

fn key(mut input: Bytes, password: &Password) -> Result<Key, EncryptionError> {
    let fault = || EncryptionError::Method("FilePass".to_owned());
    if input.u16().ok_or_else(fault)? == 0 {
        let (key, verifier) = input.u16().zip(input.u16()).ok_or_else(fault)?;
        return Ok(Key::Mask(unmask(key, verifier, password)?));
    }
    Ok(Key::Stream(Keystream::unlock(input.rest(), password)?))
}

fn reveal(stream: &[u8], key: &Key) -> Vec<u8> {
    let mut output = stream.to_vec();
    if let Key::Stream(key) = key {
        key.apply_all(&mut output, BLOCK);
    }
    let mut at = 0;
    while let Some(head) = stream.get(at..at + 4) {
        let id = u16::from_le_bytes([head[0], head[1]]);
        let size = usize::from(u16::from_le_bytes([head[2], head[3]]));
        let start = at + 4;
        let end = (start + size).min(stream.len());
        output[at..start].copy_from_slice(head);
        let open = match id {
            _ if OPEN.contains(&id) => size,
            // Место листа в потоке тоже записано открыто.
            ids::BOUND_SHEET => 4,
            _ => 0,
        };
        let open = (start + open).min(end);
        output[start..open].copy_from_slice(&stream[start..open]);
        if let Key::Mask(mask) = key {
            for (place, byte) in output[start..end].iter_mut().enumerate() {
                if start + place >= open {
                    *byte = (*byte ^ mask[(start + size + place) % 16]).rotate_right(5);
                }
            }
        }
        at = end;
    }
    output
}
