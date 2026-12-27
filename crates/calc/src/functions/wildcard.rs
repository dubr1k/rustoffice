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
        (from..symbols.len()).find(|start| self.match_from(&symbols, *start, false).is_some())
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
}
