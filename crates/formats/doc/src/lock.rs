//! Документ с паролем: расшифровка трёх потоков.

use ro_encryption::{EncryptionError, Keystream, Mask, Password, unmask};

use crate::DocError;
use crate::fib::Fib;

/// Ключ меняется через каждые полкилобайта.
const BLOCK: usize = 512;
/// Начало потока с текстом всегда открыто.
const HEAD: usize = 68;

/// Потоки документа.
#[derive(Debug, Clone, Default)]
pub struct Streams {
    pub text: Vec<u8>,
    pub table: Vec<u8>,
    pub data: Vec<u8>,
}

/// Расшифровывает потоки на месте и возвращает подошедший пароль.
pub fn unlock(
    streams: &mut Streams,
    fib: &Fib,
    passwords: &[Password],
) -> Result<Option<Password>, DocError> {
    if !fib.is_encrypted() {
        return Ok(None);
    }
    for password in passwords {
        let result = if fib.is_masked() {
            let [low, high] = [fib.key as u16, (fib.key >> 16) as u16];
            unmask(high, low, password).map(|mask| reveal_mask(streams, &mask))
        } else {
            reveal(streams, fib.key as usize, password)
        };
        match result {
            Ok(()) => return Ok(Some(password.clone())),
            Err(EncryptionError::WrongPassword) => {}
            Err(error) => return Err(DocError::Encryption(error)),
        }
    }
    Err(DocError::Locked)
}

fn reveal(streams: &mut Streams, size: usize, password: &Password) -> Result<(), EncryptionError> {
    let size = size.min(streams.table.len());
    let key = Keystream::unlock(&streams.table[..size], password)?;
    for (stream, open) in [
        (&mut streams.text, HEAD),
        (&mut streams.table, size),
        (&mut streams.data, 0),
    ] {
        let head = stream[..open.min(stream.len())].to_vec();
        key.apply_all(stream, BLOCK);
        stream[..head.len()].copy_from_slice(&head);
    }
    Ok(())
}

fn reveal_mask(streams: &mut Streams, mask: &Mask) {
    for (stream, open) in [
        (&mut streams.text, HEAD),
        (&mut streams.table, 0),
        (&mut streams.data, 0),
    ] {
        for (place, byte) in stream.iter_mut().enumerate().skip(open) {
            // Нули маска не меняет, иначе по ним был бы виден пароль.
            let shown = *byte ^ mask[place % mask.len()];
            if *byte != 0 && shown != 0 {
                *byte = shown;
            }
        }
    }
}
