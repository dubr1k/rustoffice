//! Подстановочные знаки `*`, `?` и экранирование `~`.

#[derive(Debug, Clone, PartialEq, Eq)]
enum Part {
    Any,
    One,
    Exact(u16),
}

/// Образец без учёта регистра.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Pattern {
    parts: Vec<Part>,
}

fn fold(symbol: char) -> char {
    symbol.to_lowercase().next().unwrap_or(symbol)
}

/// Знак ? занимает одну единицу UTF-16, как в LEN и MID.
fn folded_units(text: &str) -> Vec<u16> {
    let mut result = Vec::with_capacity(text.len());
    for symbol in text.chars() {
        result.extend_from_slice(fold(symbol).encode_utf16(&mut [0; 2]));
    }
    result
}

impl Pattern {
    pub fn new(text: &str) -> Self {
        let mut parts = Vec::new();
        let mut escaped = false;
        for unit in folded_units(text) {
            if escaped {
                parts.push(Part::Exact(unit));
                escaped = false;
            } else if unit == u16::from(b'~') {
                escaped = true;
            } else if unit == u16::from(b'*') {
                parts.push(Part::Any);
            } else if unit == u16::from(b'?') {
                parts.push(Part::One);
            } else {
                parts.push(Part::Exact(unit));
            }
        }
        Self { parts }
    }

    /// В условиях COUNTIF и родственных функций без * и ? тильда буквальна.
    pub fn criterion(text: &str) -> Self {
        if text.contains(['*', '?']) {
            Self::new(text)
        } else {
            Self {
                parts: folded_units(text).into_iter().map(Part::Exact).collect(),
            }
        }
    }

    pub fn has_wildcards(text: &str) -> bool {
        text.contains(['*', '?', '~'])
    }

    fn part_matches(part: &Part, symbol: u16) -> bool {
        match part {
            Part::Exact(wanted) => *wanted == symbol,
            Part::One => true,
            Part::Any => false,
        }
    }

    pub fn matches(&self, text: &str) -> bool {
        let symbols = folded_units(text);
        self.match_from(&symbols, 0, true).is_some()
    }

    /// Сопоставляет образец с началом `symbols[at..]`. Возвращает конец совпадения.
    /// При `whole` требуется совпадение до конца текста.
    fn match_from(&self, symbols: &[u16], at: usize, whole: bool) -> Option<usize> {
        let (mut part, mut position) = (0, at);
        let mut retry: Option<(usize, usize)> = None;
        loop {
            if part == self.parts.len() {
                if !whole || position == symbols.len() {
                    return Some(position);
                }
            } else if self.parts[part] == Part::Any {
                retry = Some((part, position));
                part += 1;
                continue;
            } else if position < symbols.len()
                && Self::part_matches(&self.parts[part], symbols[position])
            {
                part += 1;
                position += 1;
                continue;
            }
            // Последняя звёздочка забирает ещё один символ.
            match retry {
                Some((star, start)) if start < symbols.len() => {
                    retry = Some((star, start + 1));
                    part = star + 1;
                    position = start + 1;
                }
                _ => return None,
            }
        }
    }

    /// SEARCH разрешает начало поиска только внутри строки.
    pub fn find(&self, text: &str, from: usize) -> Option<usize> {
        let symbols = folded_units(text);
        // Если совпал префикс до первой *, достаточно одной проверки остатка.
        // Любое более позднее совпадение можно начать здесь же, отдав
        // промежуток первой звёздочке. Повторный поиск с каждой позиции
        // особенно дорог на длинной строке без подходящего окончания.
        let prefix = self.parts.split(|p| *p == Part::Any).next()?;
        let start = (from..symbols.len()).find(|&at| {
            symbols.len() - at >= prefix.len()
                && prefix
                    .iter()
                    .zip(&symbols[at..])
                    .all(|(part, &unit)| Self::part_matches(part, unit))
        })?;
        if prefix.len() == self.parts.len() || self.match_from(&symbols, start, false).is_some() {
            Some(start)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_and_finds() {
        assert!(Pattern::new("*а*б").matches("ПраваяБаБ"));
        assert!(!Pattern::new("a*b").matches("abc"));
        assert!(Pattern::new("~~*").matches("~x"));
        let text = "Statements";
        assert_eq!(Pattern::new("e").find(text, 5), Some(6));
        assert_eq!(Pattern::new("t?m").find(text, 0), Some(3));
        assert_eq!(Pattern::new("zz").find(text, 0), None);
    }

    #[test]
    fn first_prefix_covers_all_later_wildcard_matches() {
        for mask in [
            "", "*", "**", "a*b", "a??*b", "a*a*b", "?*?", "~**?", "~~*", "😀*a",
        ] {
            let pattern = Pattern::new(mask);
            for text in ["", "b", "Aa", "aaaba", "aaab", "😀a😀b", "~ab", "*a"] {
                let units = folded_units(text);
                for from in 0..=units.len() + 1 {
                    let expected = (from..units.len())
                        .find(|&start| pattern.match_from(&units, start, false).is_some());
                    assert_eq!(pattern.find(text, from), expected, "{mask} {text} {from}");
                }
            }
        }
    }

    #[test]
    fn missing_suffix_in_repeated_text() {
        let text = "a".repeat(4096);
        for lead in ["*", "a*"] {
            let pattern = Pattern::new(&format!("{lead}{}b", "a".repeat(512)));
            assert_eq!(pattern.find(&text, 0), None);
            assert_eq!(pattern.find(&format!("{text}b"), 5), Some(5));
        }
    }
}
