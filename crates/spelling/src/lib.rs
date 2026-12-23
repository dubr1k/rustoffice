//! Правописание на русском и английском.
//!
//! Пакет знает только слова и текст. Какие части документа проверять, решает
//! тот, кто его вызывает. Словари вложены в программу, файлы и сеть не нужны.

mod affixes;
mod dictionary;
mod keyboard;
mod suggest;
mod words;

use std::collections::BTreeSet;
use std::ops::Range;
use std::sync::OnceLock;

use dictionary::Dictionary;
use keyboard::{is_latin, is_russian, other_layout, untangled};
use suggest::titled;
use words::{Case, case, plain};

pub use words::words;

const RUSSIAN: &str = "оаеинтрслвкпмудяыьзбгйчюхжшцщфэъё";
const ENGLISH: &str = "esianrtolcdugmphbyfvkwzxjq";

/// Первые части сложных слов: «веб-страница», «онлайн-запись».
const LEADING: [&str; 22] = [
    "англо",
    "аудио",
    "афро",
    "бизнес",
    "блок",
    "веб",
    "вице",
    "евро",
    "интернет",
    "макси",
    "медиа",
    "мини",
    "онлайн",
    "офлайн",
    "поп",
    "пресс",
    "промо",
    "топ",
    "франко",
    "чат",
    "экс",
    "экспресс",
];

/// Слова пользователя. Регистр в них не важен.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Own(BTreeSet<String>);

impl Own {
    pub fn new(words: impl IntoIterator<Item = String>) -> Self {
        let mut own = Self::default();
        words.into_iter().for_each(|word| own.add(&word));
        own
    }

    pub fn add(&mut self, word: &str) {
        let word = plain(word.trim()).to_lowercase();
        if !word.is_empty() {
            self.0.insert(word);
        }
    }

    pub fn remove(&mut self, word: &str) {
        self.0.remove(&plain(word.trim()).to_lowercase());
    }

    pub fn has(&self, word: &str) -> bool {
        self.0.contains(&plain(word).to_lowercase())
    }

    pub fn iter(&self) -> impl Iterator<Item = &str> {
        self.0.iter().map(String::as_str)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

#[derive(Debug)]
pub struct Speller {
    russian: Dictionary,
    english: Dictionary,
}

static SHARED: OnceLock<Speller> = OnceLock::new();

/// Алфавит слова.
enum Script {
    Russian,
    English,
    /// Буквы двух алфавитов в одном слове: скорее всего, опечатка.
    Tangled,
    /// Язык, для которого словаря нет.
    Other,
}

fn script(word: &str) -> Script {
    let mut letters = word.chars().filter(|symbol| symbol.is_alphabetic());
    if !letters.clone().all(|one| is_russian(one) || is_latin(one)) {
        return Script::Other;
    }
    match (letters.clone().any(is_russian), letters.any(is_latin)) {
        (true, true) => Script::Tangled,
        (true, false) => Script::Russian,
        _ => Script::English,
    }
}

impl Speller {
    fn new() -> Self {
        let russian = [
            include_str!("../dictionaries/ru_RU.dic"),
            include_str!("../dictionaries/extra_ru.dic"),
        ];
        Self {
            russian: Dictionary::new(include_str!("../dictionaries/ru_RU.aff"), &russian),
            english: Dictionary::new(
                include_str!("../dictionaries/en_US.aff"),
                &[include_str!("../dictionaries/en_US.dic")],
            ),
        }
    }

    /// Общий для программы. Первый вызов разбирает словари, это заметно
    /// дольше кадра: из потока интерфейса нужен [`Speller::ready`].
    pub fn shared() -> &'static Self {
        SHARED.get_or_init(Self::new)
    }

    /// Уже разобранные словари.
    pub fn ready() -> Option<&'static Self> {
        SHARED.get()
    }

    /// Верно ли слово. Слово без словаря своего языка считается верным.
    pub fn is_right(&self, word: &str) -> bool {
        let word = plain(word);
        self.is_whole(&word) || (word.contains('-') && self.wrong_part(&word).is_none())
    }

    fn is_whole(&self, word: &str) -> bool {
        // Одна буква между дефисами: «e-mail», «x-координата».
        if word.chars().nth(1).is_none() {
            return true;
        }
        let dictionary = match script(word) {
            Script::Russian => &self.russian,
            Script::English => &self.english,
            Script::Tangled => return word.contains('-') && self.wrong_part(word).is_none(),
            Script::Other => return true,
        };
        if dictionary.has(word) {
            return true;
        }
        match case(word) {
            Case::Lower => false,
            Case::Title => dictionary.has(&word.to_lowercase()),
            // Часть сложного слова вроде «IT-отдел».
            Case::Upper | Case::Mixed => true,
        }
    }

    /// Номер первой неверной части слова с дефисами.
    fn wrong_part(&self, word: &str) -> Option<usize> {
        let count = word.split('-').count();
        word.split('-').enumerate().position(|(index, part)| {
            let is_last = index + 1 == count;
            !(part.is_empty()
                || self.is_whole(part)
                || (!is_last && self.is_leading(part))
                || (index > 0 && self.is_manner(word, part)))
        })
    }

    /// Первая часть сложного слова: «русско-английский», «веб-страница».
    fn is_leading(&self, part: &str) -> bool {
        let part = part.to_lowercase();
        let is_adjective = part.strip_suffix(['о', 'е']).is_some_and(|stem| {
            let endings = ["ый", "ий", "ой"];
            endings
                .iter()
                .any(|end| self.russian.has(&format!("{stem}{end}")))
        });
        is_adjective || LEADING.contains(&part.as_str())
    }

    /// Наречие: «по-русски», «по-человечески».
    fn is_manner(&self, word: &str, part: &str) -> bool {
        let is_adverb = word.to_lowercase().starts_with("по-");
        is_adverb && self.russian.has(&format!("{}й", part.to_lowercase()))
    }

    /// Ошибки в тексте по порядку.
    pub fn mistakes(&self, text: &str, own: &Own) -> Vec<Range<usize>> {
        words(text)
            .filter(|range| {
                let word = &text[range.clone()];
                !self.is_right(word) && !own.has(word)
            })
            .collect()
    }

    /// Чем заменить слово с ошибкой. Лучшие варианты в начале.
    pub fn suggest(&self, word: &str, limit: usize) -> Vec<String> {
        let word = plain(word);
        if word.contains('-') {
            return self.suggest_part(&word, limit);
        }
        let lower = word.to_lowercase();
        let mut output = Vec::new();
        let (dictionary, alphabet) = match script(&word) {
            Script::Russian => (&self.russian, RUSSIAN),
            Script::English => (&self.english, ENGLISH),
            Script::Tangled => {
                let whole = [true, false].map(|to_russian| untangled(&lower, to_russian));
                let right = whole.into_iter().flatten();
                output.extend(right.filter(|word| self.is_whole(word)));
                return restore(output, &word, limit);
            }
            Script::Other => return output,
        };
        if let Some(other) = other_layout(&lower).filter(|word| {
            let is_word = !matches!(script(word), Script::Tangled | Script::Other);
            is_word && word.chars().all(char::is_alphabetic) && self.is_whole(word)
        }) {
            output.push(other);
        }
        let left = limit.saturating_sub(output.len());
        output.extend(suggest::suggest(dictionary, &lower, alphabet, left));
        restore(output, &word, limit)
    }

    /// Подсказки к неверной части сложного слова.
    fn suggest_part(&self, word: &str, limit: usize) -> Vec<String> {
        let Some(wrong) = self.wrong_part(word) else {
            return Vec::new();
        };
        let parts: Vec<&str> = word.split('-').collect();
        let found = self.suggest(parts[wrong], limit).into_iter();
        found
            .map(|right| {
                let mut parts = parts.clone();
                parts[wrong] = &right;
                parts.join("-")
            })
            .collect()
    }
}

/// Возвращает подсказкам начертание исходного слова.
fn restore(mut found: Vec<String>, word: &str, limit: usize) -> Vec<String> {
    found.truncate(limit);
    match case(word) {
        Case::Title => found.iter().map(|word| titled(word)).collect(),
        Case::Upper => found.iter().map(|word| word.to_uppercase()).collect(),
        Case::Lower | Case::Mixed => found,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wrong(text: &str) -> Vec<&str> {
        let found = Speller::shared().mistakes(text, &Own::default());
        found.into_iter().map(|range| &text[range]).collect()
    }

    #[test]
    fn correct_text_has_no_mistakes() {
        let text = "Мы подготовили русско-английский отчёт о продажах за март. \
                    По-моему, веб-страница открывалась во-первых быстро. Анна живёт в Москве. \
                    The children don’t like John’s well-known unfinished houses.";
        assert_eq!(wrong(text), Vec::<&str>::new());
    }

    #[test]
    fn mistakes_are_found_in_both_languages() {
        let text = "Малоко и превет, recieve teh letter, сoюз";
        assert_eq!(wrong(text), ["Малоко", "превет", "recieve", "teh", "сoюз"]);
    }

    #[test]
    fn suggestions_keep_the_case() {
        let speller = Speller::shared();
        let first = |word: &str| speller.suggest(word, 5).into_iter().next();
        assert_eq!(first("Малоко").as_deref(), Some("Молоко"));
        assert_eq!(first("ghbdtn").as_deref(), Some("привет"));
        assert!(speller.suggest("recieve", 5).contains(&"receive".into()));
        assert!(
            speller
                .suggest("потомучто", 5)
                .contains(&"потому что".into())
        );
    }

    #[test]
    fn own_words_are_right() {
        let own = Own::new(["Дубрик".to_owned()]);
        assert!(Speller::shared().mistakes("дубрик", &own).is_empty());
    }
}
