//! Доказательство знания секрета.

use std::io;

use sha2::{Digest, Sha256};

/// Случайные байты от системы.
pub fn random<const N: usize>() -> io::Result<[u8; N]> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(io::Error::other)?;
    Ok(bytes)
}

/// 128 случайных бит в шестнадцатеричной записи.
pub(crate) fn nonce() -> io::Result<String> {
    Ok(hex(&random::<16>()?))
}

pub(crate) fn is_nonce(text: &str) -> bool {
    text.len() == 32 && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// Код доказывает знание секрета, не раскрывая его. Метка различает ответы
/// сторон, поэтому код одной нельзя выдать за код другой.
pub(crate) fn mac(secret: &[u8; 32], label: &[u8], caller: &str, window: &str) -> String {
    let parts: [&[u8]; 5] = [label, b"\0", caller.as_bytes(), b"\0", window.as_bytes()];
    hex(&hmac(secret, &parts))
}

/// HMAC-SHA256 по RFC 2104 для ключа не длиннее блока в 64 байта.
fn hmac(key: &[u8], parts: &[&[u8]]) -> [u8; 32] {
    let (mut inner, mut outer) = ([0x36_u8; 64], [0x5c_u8; 64]);
    for (index, byte) in key.iter().take(64).enumerate() {
        inner[index] ^= byte;
        outer[index] ^= byte;
    }
    let mut digest = Sha256::new();
    digest.update(inner);
    for part in parts {
        digest.update(part);
    }
    let first = digest.finalize();
    let mut digest = Sha256::new();
    digest.update(outer);
    digest.update(first);
    digest.finalize().into()
}

/// Сравнение без раннего выхода: время не выдаёт совпавшее начало.
pub(crate) fn same(left: &str, right: &str) -> bool {
    left.len() == right.len()
        && left
            .bytes()
            .zip(right.bytes())
            .fold(0, |difference, (a, b)| difference | (a ^ b))
            == 0
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub(crate) fn unhex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) || !text.is_ascii() {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|index| u8::from_str_radix(&text[index..index + 2], 16).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hmac_matches_rfc_4231() {
        let key = [0x0b; 20];
        let expected = "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7";
        assert_eq!(hex(&hmac(&key, &[b"Hi ", b"There"])), expected);
        let expected = "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843";
        assert_eq!(
            hex(&hmac(b"Jefe", &[b"what do ya want for nothing?"])),
            expected
        );
    }
}
