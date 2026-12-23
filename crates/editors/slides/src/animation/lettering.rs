//! Показ текста по словам или по буквам.

use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum TextUnit {
    Word,
    Letter,
}

/// Время между началом соседних букв или слов.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Gap {
    /// Доля длительности эффекта, в стотысячных.
    Share(u32),
    /// Миллисекунды.
    Time(u32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Lettering {
    pub unit: TextUnit,
    pub gap: Gap,
    /// Последняя буква идёт первой.
    pub is_backward: bool,
}

impl Lettering {
    /// Настройка, с которой PowerPoint создаёт такой эффект.
    pub fn new(unit: TextUnit) -> Self {
        Self {
            unit,
            gap: Gap::Share(10_000),
            is_backward: false,
        }
    }

    /// Время между соседними частями при такой длительности эффекта.
    pub fn wait(&self, duration: u32) -> f64 {
        match self.gap {
            Gap::Share(share) => f64::from(duration) * f64::from(share) / 100_000.0,
            Gap::Time(time) => f64::from(time),
        }
    }
}

impl TextUnit {
    /// Части текста в номерах символов. Пробелы относятся к части перед ними,
    /// поэтому части покрывают весь текст. У пустого текста частей нет.
    pub fn split(self, text: &str) -> Vec<Range<usize>> {
        let mut output: Vec<Range<usize>> = Vec::new();
        let (mut rest, mut at) = (text, 0);
        let mut after_space = true;
        while let Some(length) = ro_text::symbol_length(rest) {
            let (symbol, tail) = rest.split_at(length);
            let end = at + symbol.chars().count();
            let is_space = symbol.chars().all(char::is_whitespace);
            let begins = !is_space && (self == Self::Letter || after_space);
            match output.last_mut() {
                Some(last) if !begins => last.end = end,
                Some(_) => output.push(at..end),
                None if begins => output.push(0..end),
                None => {}
            }
            after_space = is_space;
            (rest, at) = (tail, end);
        }
        output
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_cover_the_whole_text() {
        assert_eq!(TextUnit::Word.split(" два  слова "), [0..6, 6..12]);
        assert_eq!(TextUnit::Letter.split("да\u{301} я"), [0..1, 1..4, 4..5]);
        assert!(TextUnit::Letter.split("  ").is_empty());
        assert!(TextUnit::Word.split("").is_empty());
    }
}
