//! Маска XOR: не шифр, а простая маскировка из первых версий Office.

/// Маска повторяется каждые шестнадцать байт.
pub type Mask = [u8; 16];

/// Длиннее пароль не учитывается.
const LONGEST: usize = 15;

const PAD: [u8; 15] = [
    0xBB, 0xFF, 0xFF, 0xBA, 0xFF, 0xFF, 0xB9, 0x80, 0x00, 0xBE, 0x0F, 0x00, 0xBF, 0x0F, 0x00,
];

const START: [u16; 15] = [
    0xE1F0, 0x1D0F, 0xCC9C, 0x84C0, 0x110C, 0x0E10, 0xF1CE, 0x313E, 0x1872, 0xE139, 0xD40F, 0x84F9,
    0x280C, 0xA96A, 0x4EC3,
];

const MATRIX: [u16; 105] = [
    0xAEFC, 0x4DD9, 0x9BB2, 0x2745, 0x4E8A, 0x9D14, 0x2A09, 0x7B61, 0xF6C2, 0xFDA5, 0xEB6B, 0xC6F7,
    0x9DCF, 0x2BBF, 0x4563, 0x8AC6, 0x05AD, 0x0B5A, 0x16B4, 0x2D68, 0x5AD0, 0x0375, 0x06EA, 0x0DD4,
    0x1BA8, 0x3750, 0x6EA0, 0xDD40, 0xD849, 0xA0B3, 0x5147, 0xA28E, 0x553D, 0xAA7A, 0x44D5, 0x6F45,
    0xDE8A, 0xAD35, 0x4A4B, 0x9496, 0x390D, 0x721A, 0xEB23, 0xC667, 0x9CEF, 0x29FF, 0x53FE, 0xA7FC,
    0x5FD9, 0x47D3, 0x8FA6, 0x0F6D, 0x1EDA, 0x3DB4, 0x7B68, 0xF6D0, 0xB861, 0x60E3, 0xC1C6, 0x93AD,
    0x377B, 0x6EF6, 0xDDEC, 0x45A0, 0x8B40, 0x06A1, 0x0D42, 0x1A84, 0x3508, 0x6A10, 0xAA51, 0x4483,
    0x8906, 0x022D, 0x045A, 0x08B4, 0x1168, 0x76B4, 0xED68, 0xCAF1, 0x85C3, 0x1BA7, 0x374E, 0x6E9C,
    0x3730, 0x6E60, 0xDCC0, 0xA9A1, 0x4363, 0x86C6, 0x1DAD, 0x3331, 0x6662, 0xCCC4, 0x89A9, 0x0373,
    0x06E6, 0x0DCC, 0x1021, 0x2042, 0x4084, 0x8108, 0x1231, 0x2462, 0x48C4,
];

/// Пароль по байту на знак.
pub fn bytes(password: &str) -> Vec<u8> {
    let units = password.encode_utf16().take(LONGEST);
    units
        .map(|unit| match unit.to_le_bytes() {
            [0, high] => high,
            [low, _] => low,
        })
        .collect()
}

pub fn verifier(password: &[u8]) -> u16 {
    let size = password.len() as u8;
    let all = [size].into_iter().chain(password.iter().copied());
    let turned = all.collect::<Vec<u8>>().into_iter().rev();
    let sum = turned.fold(0_u16, |sum, byte| {
        (sum >> 14 & 1 | sum << 1 & 0x7FFF) ^ u16::from(byte)
    });
    sum ^ 0xCE4B
}

pub fn key(password: &[u8]) -> u16 {
    let Some(start) = password.len().checked_sub(1) else {
        return 0;
    };
    let mut key = START[start.min(START.len() - 1)];
    let mut rows = MATRIX.iter().rev();
    for byte in password.iter().rev() {
        for bit in 0..7 {
            let Some(row) = rows.next() else {
                return key;
            };
            if byte << bit & 0x40 != 0 {
                key ^= row;
            }
        }
    }
    key
}

pub fn mask(password: &[u8]) -> Mask {
    let [low, high] = key(password).to_le_bytes();
    let filled = password.iter().chain(PAD.iter());
    let mut mask = [0; 16];
    for (at, (own, byte)) in mask.iter_mut().zip(filled).enumerate() {
        let part = if at % 2 == 0 { low } else { high };
        *own = (byte ^ part).rotate_right(1);
    }
    mask
}

#[cfg(test)]
mod tests {
    use super::verifier;

    #[test]
    fn an_empty_password_has_the_constant_verifier() {
        assert_eq!(verifier(&[]), 0xCE4B);
    }
}
