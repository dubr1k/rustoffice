//! Перемещение по тексту.
//!
//! Редакторы хранят смещения в байтах UTF-8, а библиотека окна считает
//! символы. Здесь — перевод между ними и границы слов. Все функции терпимы к
//! смещению внутри символа: оно сдвигается к его началу.

mod symbol;

use std::ops::Range;

pub use symbol::{last_symbol, next_symbol, previous_symbol, symbol_length};

/// Ближайшая граница символа не дальше `offset`.
pub fn floor(text: &str, offset: usize) -> usize {
    let mut offset = offset.min(text.len());
    while !text.is_char_boundary(offset) {
        offset -= 1;
    }
    offset
}

/// Номер символа, который начинается в байте `offset`.
pub fn char_at(text: &str, offset: usize) -> usize {
    text[..floor(text, offset)].chars().count()
}

/// Смещение символа с номером `index`. Номер за концом даёт конец текста.
pub fn byte_at(text: &str, index: usize) -> usize {
    let found = text.char_indices().nth(index);
    found.map_or(text.len(), |(offset, _)| offset)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Word,
    Space,
    Other,
}

fn class(symbol: char) -> Class {
    if symbol.is_alphanumeric() || symbol == '_' {
        Class::Word
    } else if symbol.is_whitespace() {
        Class::Space
    } else {
        Class::Other
    }
}

/// Слово, пробел или знаки вокруг точки, как при двойном щелчке.
/// На границе предпочитается слово.
pub fn word_at(text: &str, offset: usize) -> Range<usize> {
    let offset = floor(text, offset);
    let after = text[offset..].chars().next().map(class);
    let before = text[..offset].chars().next_back().map(class);
    let wanted = match (before, after) {
        (Some(Class::Word), _) | (_, Some(Class::Word)) => Class::Word,
        (_, Some(class)) | (Some(class), None) => class,
        (None, None) => return 0..0,
    };
    let start = text[..offset]
        .trim_end_matches(|c| class(c) == wanted)
        .len();
    let end = text.len()
        - text[offset..]
            .trim_start_matches(|c| class(c) == wanted)
            .len();
    start..end
}

/// Начало предыдущего слова.
pub fn previous_word(text: &str, offset: usize) -> usize {
    let head = text[..floor(text, offset)].trim_end();
    match head.chars().next_back().map(class) {
        Some(wanted) => head.trim_end_matches(|c| class(c) == wanted).len(),
        None => 0,
    }
}

/// Начало следующего слова.
pub fn next_word(text: &str, offset: usize) -> usize {
    let tail = &text[floor(text, offset)..];
    let rest = match tail.chars().next().map(class) {
        Some(wanted) => tail.trim_start_matches(|c| class(c) == wanted).trim_start(),
        None => tail,
    };
    text.len() - rest.len()
}

/// Ищет без учёта регистра, начиная с байта `from`.
pub fn find(text: &str, needle: &str, from: usize) -> Option<Range<usize>> {
    let wanted: Vec<char> = needle.chars().flat_map(char::to_lowercase).collect();
    let rest = text.get(from..)?;
    if wanted.is_empty() {
        return None;
    }
    rest.char_indices().find_map(|(at, _)| {
        let start = from + at;
        let end = matched(&text[start..], &wanted)?;
        Some(start..start + end)
    })
}

/// Длина начала текста, которое совпало с искомым.
fn matched(text: &str, wanted: &[char]) -> Option<usize> {
    let mut left = wanted;
    for (at, symbol) in text.char_indices() {
        if left.is_empty() {
            return Some(at);
        }
        for letter in symbol.to_lowercase() {
            // Буква может раскрыться в несколько знаков: совпасть должны все.
            left = left.strip_prefix(&[letter])?;
        }
    }
    left.is_empty().then_some(text.len())
}

/// Число слов. Знаки препинания сами по себе словами не считаются.
pub fn count_words(text: &str) -> usize {
    let is_word = |part: &&str| part.chars().any(char::is_alphanumeric);
    text.split_whitespace().filter(is_word).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_and_characters() {
        let text = "Я🙂Б";
        assert_eq!((char_at(text, 2), byte_at(text, 2)), (1, 6));
        // Середина символа не режется.
        assert_eq!((floor(text, 3), char_at(text, 3)), (2, 1));
        assert_eq!((byte_at(text, 9), char_at(text, 99)), (text.len(), 3));
    }

    #[test]
    fn words_under_the_cursor() {
        let text = "Итог: 37,5 руб.";
        let word = |offset: usize| &text[word_at(text, offset)];
        assert_eq!(word(0), "Итог");
        assert_eq!(word("Итог".len()), "Итог");
        assert_eq!(word("Итог: ".len()), "37");
        assert_eq!(word(text.len()), ".");
        assert_eq!(word_at("", 0), 0..0);
    }

    #[test]
    fn search_ignores_case() {
        let text = "Отчёт, ОТЧЁТ и отчёты";
        let first = find(text, "отчёт", 0).unwrap();
        let second = find(text, "Отчёт", first.end).unwrap();
        assert_eq!(&text[second.clone()], "ОТЧЁТ");
        assert!(find(text, "отчёт", second.end).is_some());
        assert_eq!(find(text, "счёт", 0), None);
        assert_eq!(find(text, "", 0), None);
        assert_eq!(find("İ", "i", 0), None);
    }

    #[test]
    fn jumps_by_words() {
        let text = "раз, два  три";
        let mut stops = vec![0];
        while *stops.last().unwrap() < text.len() {
            stops.push(next_word(text, *stops.last().unwrap()));
        }
        let parts: Vec<&str> = stops
            .windows(2)
            .map(|pair| &text[pair[0]..pair[1]])
            .collect();
        assert_eq!(parts, ["раз", ", ", "два  ", "три"]);
        assert_eq!(&text[previous_word(text, text.len())..], "три");
        assert_eq!(previous_word(text, 2), 0);
        assert_eq!(count_words("Итог — 37,5 руб."), 3);
    }
}
