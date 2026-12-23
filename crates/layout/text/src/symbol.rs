//! Видимые символы. Один знак на экране бывает записан несколькими
//! символами Unicode, и правка не должна его разрывать.

fn is_extending(symbol: char) -> bool {
    matches!(symbol,
        '\u{300}'..='\u{36F}' | '\u{483}'..='\u{489}' | '\u{200D}' | '\u{FE00}'..='\u{FE0F}'
        | '\u{1F3FB}'..='\u{1F3FF}' | '\u{20D0}'..='\u{20FF}' | '\u{E0020}'..='\u{E007F}')
}

fn is_regional(symbol: char) -> bool {
    matches!(symbol, '\u{1F1E6}'..='\u{1F1FF}')
}

/// Длина первого видимого символа в байтах: буквы с ударениями, эмодзи с оттенком,
/// последовательности с соединителем и флаги.
pub fn symbol_length(text: &str) -> Option<usize> {
    let mut symbols = text.char_indices();
    let (_, first) = symbols.next()?;
    let mut previous = first;
    let mut regional = is_regional(first);
    for (at, symbol) in symbols {
        let joined =
            is_extending(symbol) || previous == '\u{200D}' || (regional && is_regional(symbol));
        if !joined {
            return Some(at);
        }
        regional = false;
        previous = symbol;
    }
    Some(text.len())
}

/// Начало последнего видимого символа.
pub fn last_symbol(text: &str) -> Option<usize> {
    // Граница составного символа зависит от начала строки, поэтому идём вперёд
    // от недалёкого безопасного места: пробела или начала абзаца.
    let window = text
        .char_indices()
        .rev()
        .skip(1)
        .find(|(_, symbol)| symbol.is_ascii())
        .map_or(0, |(at, _)| at);
    let mut start = window;
    let mut last = None;
    while start < text.len() {
        last = Some(start);
        start += symbol_length(&text[start..])?;
    }
    last
}

/// Граница видимого символа перед точкой.
pub fn previous_symbol(text: &str, offset: usize) -> usize {
    let head = &text[..crate::floor(text, offset)];
    last_symbol(head).unwrap_or(0)
}

/// Граница видимого символа после точки.
pub fn next_symbol(text: &str, offset: usize) -> usize {
    let offset = crate::floor(text, offset);
    offset + symbol_length(&text[offset..]).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn composed_symbols_stay_whole() {
        let text = "e\u{301}👩\u{200D}🚀👍🏽🇷🇺я";
        let mut offset = 0;
        let mut count = 0;
        while offset < text.len() {
            let next = next_symbol(text, offset);
            assert_eq!(previous_symbol(text, next), offset);
            offset = next;
            count += 1;
        }
        assert_eq!(count, 5);
        assert_eq!(
            (previous_symbol(text, 0), next_symbol(text, offset)),
            (0, offset)
        );
    }
}
