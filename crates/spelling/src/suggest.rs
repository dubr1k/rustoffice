//! Подсказки: слова словаря, до которых от ошибки один шаг. Если таких нет,
//! первым шагом исправляется частая ошибка.

use crate::dictionary::Dictionary;

/// Буквы, которые путают чаще всего.
const RUSSIAN: [(&str, &str); 24] = [
    ("о", "а"),
    ("а", "о"),
    ("е", "и"),
    ("и", "е"),
    ("я", "е"),
    ("е", "я"),
    ("э", "е"),
    ("е", "э"),
    ("ы", "и"),
    ("и", "ы"),
    ("ё", "о"),
    ("о", "ё"),
    ("з", "с"),
    ("с", "з"),
    ("д", "т"),
    ("т", "д"),
    ("б", "п"),
    ("п", "б"),
    ("в", "ф"),
    ("щ", "сч"),
    ("ться", "тся"),
    ("тся", "ться"),
    ("ова", "ого"),
    ("ева", "его"),
];

/// Столько частых ошибок пробуется вместе со второй правкой.
const SECOND: usize = 12;

/// Однобуквенные слова: только с ними слово делится на такие части.
const SINGLE: &str = "аивкосуяai";

fn is_known(dictionary: &Dictionary, word: &str) -> bool {
    dictionary.offers(word)
}

/// Слово с заглавной буквы.
pub fn titled(word: &str) -> String {
    let mut symbols = word.chars();
    let first = symbols.next().into_iter().flat_map(char::to_uppercase);
    first.chain(symbols).collect()
}

/// Исправления частых ошибок: сначала из словаря, затем общие.
fn confused(dictionary: &Dictionary, word: &str) -> Vec<String> {
    let own = dictionary.affixes.confusions.iter().copied();
    let mut output = Vec::new();
    for (from, to) in own.chain(RUSSIAN) {
        for (at, _) in word.match_indices(from) {
            let tail = &word[at + from.len()..];
            output.push(format!("{}{to}{tail}", &word[..at]));
        }
    }
    // Двойная буква вместо одной и наоборот.
    for (at, symbol) in word.char_indices() {
        let end = at + symbol.len_utf8();
        output.push(match word[end..].starts_with(symbol) {
            true => format!("{}{}", &word[..at], &word[end..]),
            false => format!("{}{symbol}{}", &word[..end], &word[end..]),
        });
    }
    output
}

/// Слова на расстоянии одной правки: перестановка, пропуск, лишняя буква и
/// замена.
fn near(word: &str, alphabet: &str, sink: &mut dyn FnMut(String)) {
    let symbols: Vec<char> = word.chars().collect();
    let count = symbols.len();
    for at in 1..count {
        let mut other = symbols.clone();
        other.swap(at - 1, at);
        sink(other.into_iter().collect());
    }
    for at in 0..=count {
        for letter in alphabet.chars() {
            let head = symbols[..at].iter().copied();
            let tail = symbols[at..].iter().copied();
            sink(head.chain([letter]).chain(tail).collect());
        }
    }
    for at in 0..count {
        let head = symbols[..at].iter().copied();
        sink(head.chain(symbols[at + 1..].iter().copied()).collect());
    }
    // Первую букву путают редко, поэтому её замена идёт последней.
    for at in (1..count).chain([0]) {
        for letter in alphabet.chars() {
            let head = symbols[..at.min(count)].iter().copied();
            let tail = symbols.iter().copied().skip(at + 1);
            sink(head.chain([letter]).chain(tail).collect());
        }
    }
}

/// Два слова, между которыми пропал пробел.
fn parted(dictionary: &Dictionary, word: &str) -> Vec<String> {
    let is_word = |part: &str| match part.chars().count() {
        1 => SINGLE.contains(part),
        _ => is_known(dictionary, part),
    };
    let places = word.char_indices().skip(1).map(|(at, _)| word.split_at(at));
    places
        .filter(|(left, right)| is_word(left) && is_word(right))
        .map(|(left, right)| format!("{left} {right}"))
        .collect()
}

struct Found<'a> {
    dictionary: &'a Dictionary,
    words: Vec<String>,
    limit: usize,
}

impl Found<'_> {
    fn is_full(&self) -> bool {
        self.words.len() >= self.limit
    }

    fn add(&mut self, word: String) {
        if !self.is_full() && !self.words.contains(&word) {
            let shown = match is_known(self.dictionary, &word) {
                true => word,
                // Имя или название: в словаре оно с заглавной буквы.
                false => titled(&word),
            };
            if !self.words.contains(&shown) && is_known(self.dictionary, &shown) {
                self.words.push(shown);
            }
        }
    }
}

/// Подсказки к слову из строчных букв, лучшие в начале.
pub fn suggest(dictionary: &Dictionary, word: &str, alphabet: &str, limit: usize) -> Vec<String> {
    let mut found = Found {
        dictionary,
        words: Vec::new(),
        limit,
    };
    let confused = confused(dictionary, word);
    found.add(word.to_owned());
    for word in &confused {
        found.add(word.clone());
    }
    near(word, alphabet, &mut |word| found.add(word));
    for pair in parted(dictionary, word) {
        if !found.is_full() {
            found.words.push(pair);
        }
    }
    if found.words.is_empty() {
        for word in confused.iter().take(SECOND) {
            near(word, alphabet, &mut |word| found.add(word));
        }
    }
    found.words
}
