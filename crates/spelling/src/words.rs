//! Слова текста, которые имеет смысл проверять. Адреса, пути, имена файлов,
//! сокращения из прописных букв и слова с цифрами пропускаются.

use std::ops::Range;

/// Слово из большего числа символов не проверяется: это не слово, а данные.
const MAX_SYMBOLS: usize = 64;

fn is_joiner(symbol: char) -> bool {
    matches!(symbol, '-' | '\u{2011}' | '\'' | '’')
}

/// Не видны читателю: мягкий перенос и знак ударения.
fn is_silent(symbol: char) -> bool {
    matches!(symbol, '\u{ad}' | '\u{300}' | '\u{301}')
}

fn is_part(symbol: char) -> bool {
    symbol.is_alphanumeric() || is_joiner(symbol) || is_silent(symbol) || symbol == '_'
}

/// Точка внутри адреса или имени файла: `site.ru`, `notes.txt`.
fn has_inner_dot(chunk: &str) -> bool {
    let symbols: Vec<char> = chunk.chars().collect();
    symbols
        .windows(3)
        .any(|near| near[1] == '.' && near[0].is_alphanumeric() && near[2].is_ascii_alphanumeric())
}

fn is_address(chunk: &str) -> bool {
    chunk.contains("://")
        || chunk.contains(['@', '\\', '#'])
        || chunk.starts_with("www.")
        || chunk.starts_with('/')
        || has_inner_dot(chunk)
}

/// Начертание слова.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Case {
    Lower,
    Title,
    Upper,
    Mixed,
}

pub fn case(word: &str) -> Case {
    let mut letters = word.chars().filter(|symbol| symbol.is_alphabetic());
    let is_first_upper = letters.next().is_some_and(char::is_uppercase);
    let (mut upper, mut lower) = (0, 0);
    for symbol in letters {
        match symbol.is_uppercase() {
            true => upper += 1,
            false => lower += 1,
        }
    }
    match (is_first_upper, upper, lower) {
        (false, 0, _) => Case::Lower,
        (true, 0, 1..) => Case::Title,
        (true, _, 0) => Case::Upper,
        _ => Case::Mixed,
    }
}

/// Слово так, как оно записано в словаре: без знаков ударения и переносов, с
/// простыми апострофом и дефисом.
pub fn plain(word: &str) -> String {
    let symbols = word.chars().filter(|symbol| !is_silent(*symbol));
    symbols
        .map(|symbol| match symbol {
            '’' => '\'',
            '\u{2011}' => '-',
            other => other,
        })
        .collect()
}

fn is_checked(word: &str) -> bool {
    let count = word.chars().filter(|symbol| symbol.is_alphabetic()).count();
    (2..=MAX_SYMBOLS).contains(&count)
        && !word.contains(|symbol: char| symbol.is_numeric() || symbol == '_')
        && matches!(case(word), Case::Lower | Case::Title)
}

/// Слова одного отрезка без пробелов.
fn split(chunk: &str) -> impl Iterator<Item = Range<usize>> {
    let pieces = chunk.split(|symbol| !is_part(symbol));
    pieces.filter_map(move |piece| {
        let from = piece.as_ptr() as usize - chunk.as_ptr() as usize;
        let tail = piece.trim_start_matches(is_joiner);
        let from = from + piece.len() - tail.len();
        let word = tail.trim_end_matches(is_joiner);
        is_checked(word).then_some(from..from + word.len())
    })
}

/// Диапазоны проверяемых слов по порядку.
pub fn words(text: &str) -> impl Iterator<Item = Range<usize>> {
    let chunks = text.split(char::is_whitespace);
    chunks
        .filter(|chunk| !chunk.is_empty() && !is_address(chunk))
        .flat_map(move |chunk| {
            let start = chunk.as_ptr() as usize - text.as_ptr() as usize;
            split(chunk).map(move |range| start + range.start..start + range.end)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_is_not_checked() {
        let text = "Кто-то писал: «двух- и трёхэтажный», ООО, v2, a@b.ru, \
                    https://site.ru/путь, notes.txt, iPhone, don’t.";
        let found: Vec<&str> = words(text).map(|range| &text[range]).collect();
        assert_eq!(found, ["Кто-то", "писал", "двух", "трёхэтажный", "don’t"]);
    }
}
