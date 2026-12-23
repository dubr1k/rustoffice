//! Символы надписей: кодовые страницы Windows и шрифт Symbol.

const CP1250: &str = "€\u{81}‚\u{83}„…†‡\u{88}‰Š‹ŚŤŽŹ\u{90}‘’“”•–—\u{98}™š›śťžź\u{A0}ˇ˘Ł¤Ą¦§¨©Ş«¬\u{AD}®Ż°±˛ł´µ¶·¸ąş»Ľ˝ľżŔÁÂĂÄĹĆÇČÉĘËĚÍÎĎĐŃŇÓÔŐÖ×ŘŮÚŰÜÝŢßŕáâăäĺćçčéęëěíîďđńňóôőö÷řůúűüýţ˙";
const CP1251: &str =
    "ЂЃ‚ѓ„…†‡€‰Љ‹ЊЌЋЏђ‘’“”•–—\u{98}™љ›њќћџ\u{A0}ЎўЈ¤Ґ¦§Ё©Є«¬\u{AD}®Ї°±Ііґµ¶·ё№є»јЅѕї";
const CP1252: &str = "€\u{81}‚ƒ„…†‡ˆ‰Š‹Œ\u{8D}Ž\u{8F}\u{90}‘’“”•–—˜™š›œ\u{9D}žŸ";
/// Коды 0x20–0x7E шрифта Symbol.
const SYMBOL_LOW: &str = " !∀#∃%&∋()∗+,−./0123456789:;<=>?≅ΑΒΧΔΕΦΓΗΙϑΚΛΜΝΟΠΘΡΣΤΥςΩΞΨΖ[∴]⊥_\u{203E}αβχδεφγηιϕκλμνοπθρστυϖωξψζ{|}∼";
/// Коды 0xA1–0xFE.
const SYMBOL_HIGH: &str = "ϒ′≤⁄∞ƒ♣♦♥♠↔←↑→↓°±″≥×∝∂•÷≠≡≈…⏐⎯↵ℵℑℜ℘⊗⊕∅∩∪⊃⊇⊄⊂⊆∈∉∠∇®©™∏√⋅¬∧∨⇔⇐⇑⇒⇓◊〈®©™∑⎛⎜⎝⎡⎢⎣⎧⎨⎩⎪\u{F8FF}〉∫⌠⎮⌡⎞⎟⎠⎤⎥⎦⎫⎬⎭";

const SYMBOL: u8 = 2;

fn is_symbol(family: &str) -> bool {
    let family = family.to_lowercase();
    family == "symbol" || family == "symbol mt"
}

fn symbol(code: u8) -> Option<char> {
    match code {
        0x20..=0x7E => SYMBOL_LOW.chars().nth(usize::from(code - 0x20)),
        0xA1..=0xFE => SYMBOL_HIGH.chars().nth(usize::from(code - 0xA1)),
        _ => None,
    }
}

fn ansi(code: u8, charset: u8) -> char {
    if code < 0x80 {
        return char::from(code);
    }
    let index = usize::from(code - 0x80);
    let page = match charset {
        204 if code >= 0xC0 => {
            return char::from_u32(0x410 + u32::from(code - 0xC0)).unwrap_or('?');
        }
        204 => CP1251,
        238 => CP1250,
        _ => CP1252,
    };
    page.chars().nth(index).unwrap_or(char::from(code))
}

/// Строка в однобайтовой кодировке шрифта.
pub(crate) fn narrow(bytes: &[u8], family: &str, charset: u8) -> String {
    let own = is_symbol(family);
    let letters = bytes.iter().map(|code| match own {
        true => symbol(*code).unwrap_or(' '),
        // Прочие знаковые шрифты хранят символы в закрытой области.
        false if charset == SYMBOL => char::from_u32(0xF000 + u32::from(*code)).unwrap_or(' '),
        false => ansi(*code, charset),
    });
    letters.collect()
}

/// Строка UTF-16 с шагом каждой кодовой единицы. Шаги пары складываются.
pub(crate) fn wide(
    units: &[u16],
    steps: Option<Vec<f64>>,
    family: &str,
) -> (String, Option<Vec<f64>>) {
    let own = is_symbol(family);
    let mut text = String::new();
    let mut output = steps.as_ref().map(|_| Vec::new());
    let mut index = 0;
    for letter in char::decode_utf16(units.iter().copied()) {
        let mut letter = letter.unwrap_or(char::REPLACEMENT_CHARACTER);
        let length = letter.len_utf16();
        let code = u32::from(letter);
        let code = code.checked_sub(0xF000).unwrap_or(code);
        if own && let Some(known) = u8::try_from(code).ok().and_then(symbol) {
            letter = known;
        }
        text.push(letter);
        if let (Some(output), Some(steps)) = (&mut output, &steps) {
            let own = steps.iter().skip(index).take(length);
            output.push(own.sum());
        }
        index += length;
    }
    (text, output)
}

/// Имя шрифта до первого нуля.
pub(crate) fn name(bytes: &[u8], charset: u8) -> String {
    let end = bytes.iter().position(|byte| *byte == 0);
    let bytes = &bytes[..end.unwrap_or(bytes.len())];
    // Знаковый шрифт называется обычными буквами.
    let charset = if charset == SYMBOL { 0 } else { charset };
    bytes.iter().map(|code| ansi(*code, charset)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_follow_the_charset() {
        assert_eq!(narrow(&[0xCF, 0xF0, 0xE8], "Arial", 204), "При");
        assert_eq!(narrow(b"ab", "Symbol", 2), "αβ");
        assert_eq!(symbol(0xA3), Some('≤'));
        assert_eq!(symbol(0xE5), Some('∑'));
        assert_eq!(symbol(0xF2), Some('∫'));
        assert_eq!(SYMBOL_LOW.chars().count(), 0x7F - 0x20);
        assert_eq!(SYMBOL_HIGH.chars().count(), 0xFF - 0xA1);
        assert_eq!(CP1250.chars().count(), 128);
        assert_eq!(CP1251.chars().count(), 64);
        let (text, steps) = wide(&[0xD83D, 0xDE00, 0x41], Some(vec![3.0, 4.0, 5.0]), "");
        assert_eq!((text.as_str(), steps), ("😀A", Some(vec![7.0, 5.0])));
    }
}
