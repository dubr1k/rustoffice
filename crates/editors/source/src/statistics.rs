//! Статистика исходника без повторного обхода всего файла при вводе.
use std::ops::Range;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Statistics {
    pub words: usize,
    pub characters: usize,
    pub breaks: usize,
}

impl Statistics {
    pub fn new(text: &str) -> Self {
        Self {
            words: ro_text::count_words(text),
            characters: text.chars().count(),
            breaks: text.matches('\n').count(),
        }
    }

    pub fn replace(&mut self, text: &mut String, range: Range<usize>, with: &str) {
        // Удаление разделителя склеивает два слова, вставка разделяет одно.
        // Включаем соседей целиком, до ближайших пробельных символов Unicode.
        let start = text[..range.start]
            .rmatch_indices(char::is_whitespace)
            .next()
            .map_or(0, |(at, space)| at + space.len());
        let tail = &text[range.end..];
        let right = tail.find(char::is_whitespace).unwrap_or(tail.len());
        let old = Self::new(&text[start..range.end + right]);
        let end = range.start + with.len() + right;
        // Первый введённый символ не должен удваивать буфер большого
        // исходника. Сохраняем геометрический рост для серии вставок.
        let len = text.len() - range.len() + with.len();
        if len > text.capacity() && text.len() >= 1 << 20 {
            text.reserve_exact(len - text.len() + len / 16);
        }
        text.replace_range(range, with);
        let new = Self::new(&text[start..end]);
        self.words = self.words - old.words + new.words;
        self.characters = self.characters - old.characters + new.characters;
        self.breaks = self.breaks - old.breaks + new.breaks;
    }
}

#[cfg(test)]
mod tests {
    use super::Statistics;
    use crate::{Operation, Source};
    use ro_session::Model;

    #[test]
    fn counts_match_full_scan_after_replacements_and_undo() {
        let text = "А\u{a0}бв\r\n!🙂 x\t42\u{3000}末";
        let mut source = Source::new(text);
        let boundaries = (0..=text.len()).filter(|&at| text.is_char_boundary(at));
        for start in boundaries.clone() {
            for end in boundaries.clone().filter(|&at| at >= start) {
                for with in ["", " ", "я", "—\n5\r\n", "🙂", "\u{2003}"] {
                    let undo = source
                        .apply(&Operation {
                            range: start..end,
                            with: with.into(),
                        })
                        .unwrap();
                    let expected = Source::new(source.text()).text_counts();
                    assert_eq!(source.text_counts(), expected);
                    source.apply(&undo).unwrap();
                    assert_eq!(source, Source::new(text));
                }
            }
        }
        assert_eq!(Source::default().text_counts(), (1, 0, 0));
    }

    #[test]
    fn large_text_has_bounded_spare_capacity_after_a_small_edit() {
        let mut text = "тест ".repeat(120_000);
        let mut counts = Statistics::new(&text);
        counts.replace(&mut text, 0..0, "я");
        assert_eq!(counts, Statistics::new(&text));
        assert!(text.capacity() <= text.len() + text.len() / 8);
    }
}
