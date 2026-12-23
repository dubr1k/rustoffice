//! Однобайтовые таблицы Excel для СИМВОЛ и КОДСИМВ.

use crate::Environment;
use ro_i18n::Language;

// Порядок символов 0x80..=0xFF проверен в русской версии Excel 16.118 для Mac.
const MAC_CYRILLIC: &str = concat!(
    "АБВГДЕЖЗИЙКЛМНОПРСТУФХЦЧШЩЪЫЬЭЮЯ",
    "†°Ґ£§•¶І®©™Ђђ≠Ѓѓ∞±≤≥іµґЈЄєЇїЉљЊњ",
    "јЅ¬√ƒ≈∆«»…\u{A0}ЋћЌќѕ–—“”‘’÷„ЎўЏџ№Ёёя",
    "абвгдежзийклмнопрстуфхцчшщъыьэю€",
);

pub(super) fn decode(code: u8, environment: &Environment) -> char {
    if code >= 0x80 && environment.platform.russian_mac(environment.language) {
        return MAC_CYRILLIC
            .chars()
            .nth(usize::from(code - 0x80))
            .unwrap_or('_');
    }
    decode_ansi(code, environment.language)
}

pub(super) fn encode(symbol: char, environment: &Environment) -> u8 {
    if symbol.is_ascii() && symbol != '\0' {
        return symbol as u8;
    }
    if environment.platform.russian_mac(environment.language) {
        return MAC_CYRILLIC
            .chars()
            .position(|c| c == symbol)
            .map(|i| 0x80 + i as u8)
            .unwrap_or(b'_');
    }
    (0x80..=255u8)
        .find(|code| decode_ansi(*code, environment.language) == symbol)
        .unwrap_or(b'?')
}

/// Символ кодовой страницы Windows: 1251 для русского языка, 1252 для английского.
fn decode_ansi(code: u8, language: Language) -> char {
    if code < 0x80 {
        return char::from(code);
    }
    const CP1251: &str =
        "ЂЃ‚ѓ„…†‡€‰Љ‹ЊЌЋЏђ‘’“”•–—\u{98}™љ›њќћџ\u{A0}ЎўЈ¤Ґ¦§Ё©Є«¬\u{AD}®Ї°±Ііґµ¶·ё№є»јЅѕї";
    const CP1252: &str = "€\u{81}‚ƒ„…†‡ˆ‰Š‹Œ\u{8D}Ž\u{8F}\u{90}‘’“”•–—˜™š›œ\u{9D}žŸ";
    let index = usize::from(code - 0x80);
    match language {
        Language::Russian if code >= 0xC0 => {
            char::from_u32(0x410 + u32::from(code - 0xC0)).unwrap_or('?')
        }
        Language::Russian => CP1251.chars().nth(index).unwrap_or('?'),
        Language::English if code < 0xA0 => CP1252.chars().nth(index).unwrap_or('?'),
        Language::English => char::from(code),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_pages_are_complete() {
        for language in [Language::Russian, Language::English] {
            let symbols: std::collections::HashSet<char> =
                (1..=255).map(|code| decode_ansi(code, language)).collect();
            assert_eq!(symbols.len(), 255, "{language:?}");
        }
        assert_eq!(decode_ansi(0xC0, Language::Russian), 'А');
        assert_eq!(decode_ansi(0xB9, Language::Russian), '№');
        assert_eq!(decode_ansi(0xE9, Language::English), 'é');
    }

    #[test]
    fn mac_cyrillic_round_trip() {
        let environment = Environment {
            language: Language::Russian,
            platform: crate::TextPlatform::Mac,
            ..Environment::default()
        };
        assert_eq!(MAC_CYRILLIC.chars().count(), 128);
        for code in 1..=255 {
            assert_eq!(encode(decode(code, &environment), &environment), code);
        }
        assert_eq!(decode(134, &environment), 'Ж');
        assert_eq!(decode(222, &environment), 'ё');
        assert_eq!(decode(255, &environment), '€');
    }
}
