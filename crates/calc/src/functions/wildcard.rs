//! Подстановочные знаки `*`, `?` и экранирование `~`.

#[derive(Debug, Clone, PartialEq, Eq)]
enum Part {
    Any,
    One,
    Exact(char),
}

/// Образец без учёта регистра.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Pattern {
    parts: Vec<Part>,
}

fn fold(symbol: char) -> char {
    symbol.to_lowercase().next().unwrap_or(symbol)
}

impl Pattern {
    pub fn new(text: &str) -> Self {
        let mut parts = Vec::new();
        let mut symbols = text.chars().peekable();
        while let Some(symbol) = symbols.next() {
            parts.push(match symbol {
                '*' => Part::Any,
                '?' => Part::One,
                '~' => match symbols.next_if(|next| matches!(next, '*' | '?' | '~')) {
                    Some(next) => Part::Exact(next),
                    None => Part::Exact('~'),
                },
                other => Part::Exact(fold(other)),
            });
        }
        Self { parts }
    }

    pub fn has_wildcards(text: &str) -> bool {
        text.contains(['*', '?', '~'])
    }

    fn part_matches(part: &Part, symbol: char) -> bool {
        match part {
            Part::Exact(wanted) => *wanted == symbol,
            Part::One => true,
            Part::Any => false,
        }
    }

    pub fn matches(&self, text: &str) -> bool {
        let symbols: Vec<char> = text.chars().map(fold).collect();
        self.match_from(&symbols, 0, true).is_some()
    }

    /// Сопоставляет образец с началом `symbols[at..]`. Возвращает конец совпадения.
    /// При `whole` требуется совпадение до конца текста.
    fn match_from(&self, symbols: &[char], at: usize, whole: bool) -> Option<usize> {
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

    /// Первая позиция совпадения внутри текста, в символах, начиная с `from`.
    pub fn find(&self, text: &[char], from: usize) -> Option<usize> {
        let symbols: Vec<char> = text.iter().map(|symbol| fold(*symbol)).collect();
        (from..=symbols.len()).find(|start| self.match_from(&symbols, *start, false).is_some())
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
        let text: Vec<char> = "Statements".chars().collect();
        assert_eq!(Pattern::new("e").find(&text, 5), Some(6));
        assert_eq!(Pattern::new("t?m").find(&text, 0), Some(3));
        assert_eq!(Pattern::new("zz").find(&text, 0), None);
    }
}
