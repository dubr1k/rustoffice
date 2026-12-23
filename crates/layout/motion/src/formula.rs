//! Формулы анимации: `#ppt_x-.2`, `#ppt_w*sin(2.5*pi*$)`.

/// Наибольшая вложенность скобок. Запись приходит из чужого файла.
const DEPTH: usize = 32;

/// Исходные место и размер фигуры в долях слайда и число ключа.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct Known {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub key: f64,
}

/// Вычисляет формулу. `None` — запись непонятна.
pub(crate) fn evaluate(text: &str, known: &Known) -> Option<f64> {
    let mut parser = Parser {
        rest: text.trim(),
        known,
        depth: 0,
    };
    let value = parser.sum()?;
    (parser.rest.trim().is_empty() && value.is_finite()).then_some(value)
}

struct Parser<'a> {
    rest: &'a str,
    known: &'a Known,
    depth: usize,
}

impl Parser<'_> {
    fn take(&mut self, symbol: char) -> bool {
        self.rest = self.rest.trim_start();
        match self.rest.strip_prefix(symbol) {
            Some(rest) => {
                self.rest = rest;
                true
            }
            None => false,
        }
    }

    fn sum(&mut self) -> Option<f64> {
        let mut value = self.product()?;
        loop {
            if self.take('+') {
                value += self.product()?;
            } else if self.take('-') {
                value -= self.product()?;
            } else {
                return Some(value);
            }
        }
    }

    fn product(&mut self) -> Option<f64> {
        let mut value = self.power()?;
        loop {
            if self.take('*') {
                value *= self.power()?;
            } else if self.take('/') {
                value /= self.power()?;
            } else if self.take('%') {
                value %= self.power()?;
            } else {
                return Some(value);
            }
        }
    }

    fn power(&mut self) -> Option<f64> {
        let base = self.sign()?;
        match self.take('^') {
            true => Some(base.powf(self.sign()?)),
            false => Some(base),
        }
    }

    fn sign(&mut self) -> Option<f64> {
        let mut factor = 1.0;
        loop {
            if self.take('-') {
                factor = -factor;
            } else if !self.take('+') {
                return Some(factor * self.atom()?);
            }
        }
    }

    fn atom(&mut self) -> Option<f64> {
        if self.take('(') {
            self.depth += 1;
            if self.depth > DEPTH {
                return None;
            }
            let value = self.sum()?;
            self.depth -= 1;
            return self.take(')').then_some(value);
        }
        if self.take('$') {
            return Some(self.known.key);
        }
        self.rest = self.rest.trim_start();
        let is_number = |c: char| c.is_ascii_digit() || c == '.';
        let end = self.rest.find(|c: char| !is_number(c));
        let end = end.unwrap_or(self.rest.len());
        if end > 0 {
            let (number, rest) = self.rest.split_at(end);
            self.rest = rest;
            return number.parse().ok();
        }
        let is_word = |c: char| c.is_ascii_alphanumeric() || matches!(c, '#' | '_' | '.');
        let end = self.rest.find(|c: char| !is_word(c));
        let (word, rest) = self.rest.split_at(end.unwrap_or(self.rest.len()));
        self.rest = rest;
        self.word(word)
    }

    fn word(&mut self, word: &str) -> Option<f64> {
        let known = self.known;
        match word.trim_start_matches('#') {
            "ppt_x" => return Some(known.x),
            "ppt_y" => return Some(known.y),
            "ppt_w" => return Some(known.width),
            "ppt_h" => return Some(known.height),
            "pi" => return Some(std::f64::consts::PI),
            "e" => return Some(std::f64::consts::E),
            _ => {}
        }
        if !self.take('(') {
            return None;
        }
        self.depth += 1;
        if self.depth > DEPTH {
            return None;
        }
        let first = self.sum()?;
        let second = match self.take(',') {
            true => Some(self.sum()?),
            false => None,
        };
        self.depth -= 1;
        if !self.take(')') {
            return None;
        }
        Some(match (word, second) {
            ("sin", None) => first.sin(),
            ("cos", None) => first.cos(),
            ("tan", None) => first.tan(),
            ("asin", None) => first.asin(),
            ("acos", None) => first.acos(),
            ("atan", None) => first.atan(),
            ("sqrt", None) => first.sqrt(),
            ("abs", None) => first.abs(),
            ("exp", None) => first.exp(),
            ("ln", None) => first.ln(),
            ("log", None) => first.log10(),
            ("ceil", None) => first.ceil(),
            ("floor", None) => first.floor(),
            ("deg", None) => first.to_degrees(),
            ("rad", None) => first.to_radians(),
            ("rand", None) => first * 0.5,
            ("min", Some(second)) => first.min(second),
            ("max", Some(second)) => first.max(second),
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formulas_of_powerpoint_are_understood() {
        let known = Known {
            x: 0.5,
            y: 0.25,
            width: 0.2,
            height: 0.1,
            key: 0.5,
        };
        let cases = [
            ("#ppt_x", 0.5),
            ("1+#ppt_h/2", 1.05),
            ("0-#ppt_w/2", -0.1),
            ("#ppt_x-.2", 0.3),
            ("2/3*#ppt_w", 0.2 * 2.0 / 3.0),
            ("ppt_y+(1-$)*max(0.1, .3)", 0.4),
            ("#ppt_w*sin(pi*$)", 0.2),
            ("-2^2", 4.0),
        ];
        for (text, wanted) in cases {
            let found = evaluate(text, &known).unwrap();
            assert!((found - wanted).abs() < 1e-9, "{text} = {found}");
        }
        for wrong in ["", "1+", "#ppt_q", "sin 1", "(1", "1/0", "abs(1"] {
            assert_eq!(evaluate(wrong, &known), None, "{wrong}");
        }
        let deep = "(".repeat(5000);
        assert_eq!(evaluate(&deep, &known), None);
    }
}
