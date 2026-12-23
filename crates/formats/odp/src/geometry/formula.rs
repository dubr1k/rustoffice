//! Формулы готовых фигур OpenDocument: `$0 * logwidth / 21600`.

use std::collections::HashMap;

/// Глубже настоящие формулы не вкладывают.
const MAX_DEPTH: usize = 64;

/// Величины, от которых зависят формулы.
pub(super) struct Values {
    pub modifiers: Vec<f64>,
    /// Тексты формул по имени. Каждая считается один раз.
    pub equations: HashMap<String, String>,
    /// Именованные величины: `left`, `logwidth`.
    pub known: HashMap<&'static str, f64>,
    pub ready: HashMap<String, f64>,
}

impl Values {
    /// Значение слова пути: числа, модификатора или формулы.
    pub fn word(&mut self, word: &str) -> f64 {
        self.formula(word, 0)
    }

    fn formula(&mut self, text: &str, depth: usize) -> f64 {
        if depth > MAX_DEPTH {
            return 0.0;
        }
        let mut parser = Parser {
            text,
            at: 0,
            values: self,
            depth,
        };
        let value = parser.sum();
        if value.is_finite() { value } else { 0.0 }
    }

    fn named(&mut self, name: &str, depth: usize) -> f64 {
        if let Some(value) = self.ready.get(name) {
            return *value;
        }
        let Some(text) = self.equations.get(name).cloned() else {
            return 0.0;
        };
        // Формула, которая зависит от себя, считается нулём.
        self.ready.insert(name.to_owned(), 0.0);
        let value = self.formula(&text, depth + 1);
        self.ready.insert(name.to_owned(), value);
        value
    }
}

struct Parser<'t, 'v> {
    text: &'t str,
    at: usize,
    values: &'v mut Values,
    depth: usize,
}

impl Parser<'_, '_> {
    fn peek(&mut self) -> Option<char> {
        let rest = &self.text[self.at..];
        let trimmed = rest.trim_start();
        self.at += rest.len() - trimmed.len();
        trimmed.chars().next()
    }

    fn eat(&mut self, wanted: char) -> bool {
        let is_next = self.peek() == Some(wanted);
        if is_next {
            self.at += wanted.len_utf8();
        }
        is_next
    }

    fn sum(&mut self) -> f64 {
        let mut value = self.product();
        loop {
            if self.eat('+') {
                value += self.product();
            } else if self.eat('-') {
                value -= self.product();
            } else {
                return value;
            }
        }
    }

    fn product(&mut self) -> f64 {
        let mut value = self.single();
        loop {
            if self.eat('*') {
                value *= self.single();
            } else if self.eat('/') {
                let divisor = self.single();
                value = if divisor == 0.0 { 0.0 } else { value / divisor };
            } else {
                return value;
            }
        }
    }

    fn single(&mut self) -> f64 {
        self.depth += 1;
        let value = match self.depth > MAX_DEPTH {
            true => 0.0,
            false => self.value(),
        };
        self.depth -= 1;
        value
    }

    fn value(&mut self) -> f64 {
        match self.peek() {
            Some('-') => {
                self.at += 1;
                -self.single()
            }
            Some('+') => {
                self.at += 1;
                self.single()
            }
            Some('(') => {
                self.at += 1;
                let value = self.sum();
                self.eat(')');
                value
            }
            Some('$') => {
                self.at += 1;
                let index = self.take(|symbol| symbol.is_ascii_digit());
                let index: Option<usize> = index.parse().ok();
                let known = index.and_then(|index| self.values.modifiers.get(index));
                known.copied().unwrap_or(0.0)
            }
            Some('?') => {
                self.at += 1;
                let name = self.take(|symbol| symbol.is_alphanumeric() || symbol == '_');
                let depth = self.depth;
                self.values.named(&name, depth)
            }
            Some(symbol) if symbol.is_ascii_digit() || symbol == '.' => self.number(),
            Some(symbol) if symbol.is_ascii_alphabetic() => {
                let name = self.take(|symbol| symbol.is_ascii_alphanumeric());
                match self.eat('(') {
                    true => self.call(&name),
                    false => self.values.known.get(name.as_str()).copied().unwrap_or(0.0),
                }
            }
            _ => 0.0,
        }
    }

    fn number(&mut self) -> f64 {
        let start = self.at;
        self.take(|symbol| symbol.is_ascii_digit() || symbol == '.');
        let rest = &self.text[self.at..];
        // Порядок числа: `1e-3`.
        if rest.starts_with(['e', 'E']) {
            let tail = rest[1..].trim_start_matches(['+', '-']);
            if tail.starts_with(|symbol: char| symbol.is_ascii_digit()) {
                self.at += rest.len() - tail.len();
                self.take(|symbol| symbol.is_ascii_digit());
            }
        }
        self.text[start..self.at].parse().unwrap_or(0.0)
    }

    fn take(&mut self, fits: impl Fn(char) -> bool) -> String {
        let rest = &self.text[self.at..];
        let end = rest.find(|symbol| !fits(symbol)).unwrap_or(rest.len());
        self.at += end;
        rest[..end].to_owned()
    }

    fn call(&mut self, name: &str) -> f64 {
        let mut values = vec![self.sum()];
        while self.eat(',') {
            values.push(self.sum());
        }
        self.eat(')');
        let first = values[0];
        let second = values.get(1).copied().unwrap_or(0.0);
        match name {
            "abs" => first.abs(),
            "sqrt" => first.max(0.0).sqrt(),
            "sin" => first.sin(),
            "cos" => first.cos(),
            "tan" => first.tan(),
            "atan" => first.atan(),
            "atan2" => first.atan2(second),
            "min" => first.min(second),
            "max" => first.max(second),
            // Условие истинно, если число больше нуля.
            "if" if first > 0.0 => second,
            "if" => values.get(2).copied().unwrap_or(0.0),
            _ => 0.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formulas_are_calculated() {
        let equations = [
            ("f0", "$0 *2+left"),
            ("f1", "if(?f0 - 7,?f0 ,1)"),
            ("f2", "?f2 +1"),
        ];
        let mut values = Values {
            modifiers: vec![5.0],
            equations: equations
                .map(|(name, text)| (name.to_owned(), text.to_owned()))
                .into(),
            known: [("left", 1.0)].into(),
            ready: HashMap::new(),
        };
        assert_eq!(values.word("?f1"), 11.0);
        assert_eq!(values.word("?f2"), 1.0);
        assert_eq!(values.word("-(3-1)/4"), -0.5);
        assert_eq!(values.word("1/0"), 0.0);
        assert_eq!(values.word("max(2,1e1)"), 10.0);
    }
}
