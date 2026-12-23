//! Что в исправлении распознанного слова стоит сверить со сканом.

use ro_i18n::{Language, Phrase};
use ro_pdf::OcrWord;

/// Замечания к замене слова.
pub(super) fn find(before: &OcrWord, after: &str, language: Language) -> Vec<String> {
    const SURE: Phrase = Phrase::new(
        "слово было распознано уверенно",
        "the word was recognized with confidence",
    );
    const DIGITS: Phrase = Phrase::new(
        "изменились цифры, сверьте их со сканом",
        "the digits have changed, check them against the scan",
    );
    const OTHER: Phrase = Phrase::new(
        "новое слово мало похоже на распознанное",
        "the new word has little in common with the recognized one",
    );
    let digits = |text: &str| -> String { text.chars().filter(char::is_ascii_digit).collect() };
    let (old, new) = (letters(&before.text), letters(after));
    let longest = old.len().max(new.len());
    [
        (!before.is_doubtful(), SURE),
        (digits(&before.text) != digits(after), DIGITS),
        (distance(&old, &new) * 2 > longest, OTHER),
    ]
    .into_iter()
    .filter(|(is_met, _)| *is_met)
    .map(|(_, text)| text.get(language).to_owned())
    .collect()
}

fn letters(text: &str) -> Vec<char> {
    // Слово длиннее сравнивать незачем: это уже не слово.
    text.to_lowercase().chars().take(100).collect()
}

/// Сколько букв нужно заменить, добавить или убрать.
fn distance(old: &[char], new: &[char]) -> usize {
    let mut row: Vec<usize> = (0..=new.len()).collect();
    for (index, letter) in old.iter().enumerate() {
        let mut corner = index;
        row[0] = index + 1;
        for (place, other) in new.iter().enumerate() {
            let replaced = corner + usize::from(letter != other);
            corner = row[place + 1];
            row[place + 1] = replaced.min(corner + 1).min(row[place] + 1);
        }
    }
    row[new.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count(before: &str, confidence: f32, after: &str) -> usize {
        let word = OcrWord {
            text: before.to_owned(),
            confidence,
            rect: ro_pdf::Rect::default(),
            corrected: false,
            line: 0,
        };
        find(&word, after, Language::Russian).len()
    }

    #[test]
    fn a_small_fix_of_a_doubtful_word_raises_no_doubts() {
        assert_eq!(count("счету", 60.0, "счёту"), 0);
        assert_eq!(count("счету", 95.0, "счёту"), 1);
        assert_eq!(count("1О5", 60.0, "105"), 1);
        assert_eq!(count("счету", 60.0, "договор"), 1);
    }
}
