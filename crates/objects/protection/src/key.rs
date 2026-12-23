//! Короткий ключ пароля из старых версий Word. Новые версии хешируют его
//! вместо самого пароля. Здесь же короткий ключ Excel до 2013 года.

/// Word учитывает только начало пароля.
const LENGTH: usize = 15;
/// Начальное старшее слово по длине пароля.
const START: [u16; LENGTH] = [
    0xE1F0, 0x1D0F, 0xCC9C, 0x84C0, 0x110C, 0x0E10, 0xF1CE, 0x313E, 0x1872, 0xE139, 0xD40F, 0x84F9,
    0x280C, 0xA96A, 0x4EC3,
];
/// Слово младшего бита каждого знака. Слова остальных битов получаются
/// сдвигом, как в CRC-16.
const FIRST: [u16; LENGTH] = [
    0xAEFC, 0x7B61, 0x4563, 0x0375, 0xD849, 0x6F45, 0xEB23, 0x47D3, 0xB861, 0x45A0, 0xAA51, 0x76B4,
    0x3730, 0x3331, 0x1021,
];

fn shifted(word: u16) -> u16 {
    let carry = if word & 0x8000 == 0 { 0 } else { 0x1021 };
    word << 1 ^ carry
}

fn turned(word: u16) -> u16 {
    word >> 14 & 1 | word << 1 & 0x7FFF
}

/// Ключ в том виде, в котором его хеширует Word: восемь шестнадцатеричных
/// цифр, младшие байты впереди.
pub fn word_key(password: &str) -> String {
    let units = password.encode_utf16().take(LENGTH);
    let bytes: Vec<u8> = units
        .map(|unit| match unit.to_le_bytes() {
            [0, high] => high,
            [low, _] => low,
        })
        .collect();
    let Some(start) = bytes.len().checked_sub(1).and_then(|last| START.get(last)) else {
        return "00000000".to_owned();
    };
    let mut high = *start;
    for (byte, first) in bytes.iter().zip(&FIRST[LENGTH - bytes.len()..]) {
        let mut word = *first;
        for bit in 0..7 {
            if byte >> bit & 1 == 1 {
                high ^= word;
            }
            word = shifted(word);
        }
    }
    let low = bytes
        .iter()
        .rev()
        .fold(0, |word, byte| turned(word) ^ u16::from(*byte));
    let low = turned(low) ^ bytes.len() as u16 ^ 0xCE4B;
    let ([a, b], [c, d]) = (low.to_le_bytes(), high.to_le_bytes());
    format!("{a:02X}{b:02X}{c:02X}{d:02X}")
}

/// Байт знака в кодировке старой книги. Русские буквы Excel писал в
/// Windows-1251.
fn old_byte(symbol: char) -> u8 {
    match symbol {
        'А'..='я' => 0xC0 + (u32::from(symbol) - u32::from('А')) as u8,
        'Ё' => 0xA8,
        'ё' => 0xB8,
        _ => u32::from(symbol) as u8,
    }
}

/// Ключ листа или книги из атрибута `password`.
pub fn short_key(password: &str) -> u16 {
    let bytes: Vec<u8> = password.chars().map(old_byte).collect();
    let mixed = bytes
        .iter()
        .rev()
        .fold(0, |key, byte| turned(key ^ u16::from(*byte)));
    mixed ^ bytes.len() as u16 ^ 0xCE4B
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Пример из описания формата.
    #[test]
    fn key_matches_the_published_example() {
        assert_eq!(word_key("Example"), "7EEDCE64");
        assert_eq!(word_key(""), "00000000");
        assert_eq!(
            word_key("Очень длинный пароль"),
            word_key("Очень длинный п")
        );
    }

    #[test]
    fn words_of_the_other_bits_follow_the_first() {
        let row: Vec<u16> = std::iter::successors(Some(0x1021), |word| Some(shifted(*word)))
            .take(7)
            .collect();
        assert_eq!(
            row,
            [0x1021, 0x2042, 0x4084, 0x8108, 0x1231, 0x2462, 0x48C4]
        );
    }
}
