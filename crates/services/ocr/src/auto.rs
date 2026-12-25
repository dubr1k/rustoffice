//! Выбор словаря для одной области по результату первого распознавания.

use crate::Word;

/// Код режима RustOffice. В аргументы Tesseract попадают только имена словарей.
pub const AUTO_LANGUAGES: &str = "auto";

/// По короткому номеру, инициалам или неуверенному ответу язык не определяем.
/// Два алфавита даже в одном слове сохраняют исходный двуязычный результат.
pub(super) fn single(words: &[Word]) -> Option<&'static str> {
    let mut language = None;
    let mut clear = 0;
    for word in words {
        for letter in word.text.chars() {
            let code = match letter {
                'А'..='я' | 'Ё' | 'ё' => "rus",
                'A'..='Z' | 'a'..='z' => "eng",
                c if c.is_alphabetic() => return None,
                _ => continue,
            };
            if language.is_some_and(|known| known != code) {
                return None;
            }
            language = Some(code);
            if word.confidence >= 75. {
                clear += 1;
            }
        }
    }
    if clear < 4 {
        return None;
    }
    language
}

/// Повторный проход не должен терять цифры или снижать оценку текста.
/// Сумма по символам учитывает и пропущенные слова.
pub(super) fn accept(language: &str, first: &[Word], retry: &[Word]) -> bool {
    // Учитываем и знак, и десятичный разделитель, и границы чисел.
    fn numbers(words: &[Word]) -> impl Iterator<Item = &str> {
        words
            .iter()
            .flat_map(|w| w.text.split_whitespace())
            .filter(|text| text.chars().any(|c| c.is_ascii_digit()))
    }
    fn score(words: &[Word]) -> f64 {
        words
            .iter()
            .map(|w| {
                let count = w.text.chars().filter(|c| c.is_alphanumeric()).count();
                count as f64 * f64::from(w.confidence)
            })
            .sum()
    }
    single(retry) == Some(language)
        && numbers(first).eq(numbers(retry))
        && score(retry) >= score(first)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::table::parse;

    fn sample(text: &str, confidence: u8) -> Vec<Word> {
        parse(&format!(
            "5\t1\t1\t1\t1\t1\t0\t0\t9\t8\t{confidence}\t{text}"
        ))
    }

    #[test]
    fn auto_keeps_uncertain_or_mixed_text_bilingual() {
        assert_eq!(single(&sample("Ёжик", 90)), Some("rus"));
        assert_eq!(single(&sample("Total-123", 89)), Some("eng"));
        for text in [
            "",
            "№ 42",
            "г.",
            "ИП",
            "заказ A12",
            "Office Москва",
            "Aбзац",
            "Ελλάδα",
        ] {
            assert_eq!(single(&sample(text, 99)), None, "{text}");
        }
        assert_eq!(single(&sample("Сомнения", 30)), None);
        let mut both = sample("Total", 93);
        both.extend(sample("Итого", 95));
        assert_eq!(single(&both), None);
    }

    #[test]
    fn auto_rejects_lost_words_changed_digits_or_less_reliable_result() {
        let first = sample("Invoice number 159", 90);
        for (text, confidence) in [
            ("Invoice 159", 95),
            ("Invoice number 519", 99),
            ("Invoice number 15.9", 99),
            ("Invoice number 159", 80),
        ] {
            assert!(!accept("eng", &first, &sample(text, confidence)));
        }
        assert!(accept("eng", &first, &sample("Invoice number 159", 94)));
    }
}
