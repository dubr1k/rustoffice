//! AES в тех режимах, которые применяет Office. Дополнения до блока нет:
//! настоящая длина данных записана отдельно.

use aes::cipher::{
    Block, BlockCipherDecrypt, BlockModeDecrypt, BlockModeEncrypt, KeyInit, KeyIvInit,
};
use aes::{Aes128, Aes192, Aes256};
use cbc::{Decryptor, Encryptor};

pub const BLOCK: usize = 16;

/// Выполняет выражение с шифром, который подходит длине ключа.
macro_rules! with {
    ($key:expr, $kind:ident => $body:expr) => {
        match $key.len() {
            16 => {
                type $kind = Aes128;
                $body
            }
            24 => {
                type $kind = Aes192;
                $body
            }
            32 => {
                type $kind = Aes256;
                $body
            }
            _ => None,
        }
    };
}

/// Данные блоками. `None` — длина не кратна блоку.
fn blocks(data: &mut [u8]) -> Option<&mut [Block<Aes128>]> {
    let (blocks, rest) = Block::<Aes128>::slice_as_chunks_mut(data);
    rest.is_empty().then_some(blocks)
}

/// Расшифровывает на месте сцепленные блоки.
pub fn decrypt(key: &[u8], start: &[u8], data: &mut [u8]) -> Option<()> {
    with!(key, Aes => {
        let mut cipher = Decryptor::<Aes>::new_from_slices(key, start).ok()?;
        cipher.decrypt_blocks(blocks(data)?);
        Some(())
    })
}

/// Шифрует на месте сцепленные блоки.
pub fn encrypt(key: &[u8], start: &[u8], data: &mut [u8]) -> Option<()> {
    with!(key, Aes => {
        let mut cipher = Encryptor::<Aes>::new_from_slices(key, start).ok()?;
        cipher.encrypt_blocks(blocks(data)?);
        Some(())
    })
}

/// Расшифровывает на месте независимые блоки: так делал Office 2007.
pub fn decrypt_plain(key: &[u8], data: &mut [u8]) -> Option<()> {
    with!(key, Aes => {
        let cipher = Aes::new_from_slice(key).ok()?;
        cipher.decrypt_blocks(blocks(data)?);
        Some(())
    })
}
