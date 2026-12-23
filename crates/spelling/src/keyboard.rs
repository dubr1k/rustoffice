//! Набор в чужой раскладке и похожие буквы двух алфавитов.

const LATIN: &str = "qwertyuiop[]asdfghjkl;'zxcvbnm,.`";
const RUSSIAN: &str = "йцукенгшщзхъфывапролджэячсмитьбюё";

/// Буквы, которые выглядят одинаково.
const TWINS: [(char, char); 11] = [
    ('a', 'а'),
    ('e', 'е'),
    ('o', 'о'),
    ('p', 'р'),
    ('c', 'с'),
    ('y', 'у'),
    ('x', 'х'),
    ('k', 'к'),
    ('m', 'м'),
    ('t', 'т'),
    ('b', 'в'),
];

pub fn is_latin(symbol: char) -> bool {
    symbol.is_ascii_alphabetic()
}

pub fn is_russian(symbol: char) -> bool {
    matches!(symbol, 'а'..='я' | 'А'..='Я' | 'ё' | 'Ё')
}

/// Слово, набранное теми же клавишами в другой раскладке. Ждёт строчные буквы.
pub fn other_layout(word: &str) -> Option<String> {
    let is_from_latin = word.chars().next().is_some_and(is_latin);
    let (from, to) = match is_from_latin {
        true => (LATIN, RUSSIAN),
        false => (RUSSIAN, LATIN),
    };
    let swap = |symbol| from.chars().position(|key| key == symbol);
    word.chars()
        .map(|symbol| to.chars().nth(swap(symbol)?))
        .collect()
}

/// Заменяет похожие буквы так, чтобы слово целиком было в одном алфавите.
pub fn untangled(word: &str, to_russian: bool) -> Option<String> {
    let convert = |symbol: char| {
        let is_right = match to_russian {
            true => is_russian(symbol),
            false => is_latin(symbol),
        };
        if is_right || !symbol.is_alphabetic() {
            return Some(symbol);
        }
        TWINS.iter().find_map(|(latin, russian)| match to_russian {
            true => (*latin == symbol).then_some(*russian),
            false => (*russian == symbol).then_some(*latin),
        })
    };
    word.chars().map(convert).collect()
}
