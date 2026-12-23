//! Знаки символьных шрифтов. PowerPoint хранит букву шрифта, OpenDocument —
//! знак из частной области Юникода.

const START: u32 = 0xF000;

pub(crate) fn is_symbolic(font: Option<&str>) -> bool {
    font.is_some_and(|font| {
        let name = font.to_lowercase();
        name.starts_with("wingdings") || name == "symbol" || name == "webdings"
    })
}

/// Знак для файла.
pub(crate) fn file(font: Option<&str>, letter: char) -> char {
    match u32::from(letter) {
        code @ 0x21..=0xFF if is_symbolic(font) => char::from_u32(START + code).unwrap_or(letter),
        _ => letter,
    }
}

/// Буква шрифта по знаку из файла.
pub(crate) fn letter(font: Option<&str>, symbol: char) -> char {
    match u32::from(symbol) {
        code @ 0xF021..=0xF0FF if is_symbolic(font) => {
            char::from_u32(code - START).unwrap_or(symbol)
        }
        _ => symbol,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_of_symbol_fonts_go_there_and_back() {
        let font = Some("Wingdings");
        assert_eq!(file(font, 'l'), '\u{F06C}');
        assert_eq!(letter(font, file(font, 'l')), 'l');
        assert_eq!(file(Some("Arial"), 'l'), 'l');
        assert_eq!(file(font, '•'), '•');
    }
}
