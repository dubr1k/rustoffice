//! Разбор адресов и наборов MDX, которые пишут в функциях CUBE.

use crate::fault::Fault;

/// Глубже вложенных выражений не бывает, а стек разбора не бесконечен.
const MAX_DEPTH: usize = 64;

/// Часть адреса: `[Имя]`, имя без скобок или ключ `&[Значение]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Part {
    pub text: String,
    pub is_key: bool,
    /// Имя без скобок может оказаться свойством: `Children`, `Members`.
    pub is_bare: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Sign {
    Add,
    Subtract,
    /// В наборе — декартово произведение, в числе — умножение.
    Multiply,
    Divide,
    Equal,
    Unequal,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    And,
    Or,
    /// Члены от одного до другого.
    Between,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Term {
    Path(Vec<Part>),
    /// Выражение в круглых скобках: кортеж или просто группировка.
    Tuple(Vec<Term>),
    Set(Vec<Term>),
    Call(String, Vec<Term>),
    Number(f64),
    Pair(Sign, Box<Term>, Box<Term>),
    Not(Box<Term>),
    Negative(Box<Term>),
}

fn wrong() -> Fault {
    Fault::new(
        "адрес в модели записан неверно",
        "the member or set expression is not valid",
    )
}

pub(super) fn parse(text: &str) -> Result<Term, Fault> {
    let mut parser = Parser {
        rest: text,
        depth: 0,
    };
    let term = parser.any()?;
    parser.skip();
    if parser.rest.is_empty() {
        Ok(term)
    } else {
        Err(wrong())
    }
}

struct Parser<'t> {
    rest: &'t str,
    depth: usize,
}

impl Parser<'_> {
    fn skip(&mut self) {
        self.rest = self.rest.trim_start();
    }

    fn take(&mut self, mark: &str) -> bool {
        self.skip();
        match self.rest.strip_prefix(mark) {
            Some(rest) => {
                self.rest = rest;
                true
            }
            None => false,
        }
    }

    fn word(&mut self, word: &str) -> bool {
        self.skip();
        let Some(start) = self.rest.get(..word.len()) else {
            return false;
        };
        let next = self.rest[word.len()..].chars().next();
        let is_whole = !next.is_some_and(|own| own.is_alphanumeric() || own == '_');
        if start.eq_ignore_ascii_case(word) && is_whole {
            self.rest = &self.rest[word.len()..];
            return true;
        }
        false
    }

    fn pair(sign: Sign, left: Term, right: Term) -> Term {
        Term::Pair(sign, Box::new(left), Box::new(right))
    }

    fn any(&mut self) -> Result<Term, Fault> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(wrong());
        }
        let mut left = self.all()?;
        while self.word("or") {
            left = Self::pair(Sign::Or, left, self.all()?);
        }
        self.depth -= 1;
        Ok(left)
    }

    fn all(&mut self) -> Result<Term, Fault> {
        let mut left = self.comparison()?;
        while self.word("and") {
            left = Self::pair(Sign::And, left, self.comparison()?);
        }
        Ok(left)
    }

    fn comparison(&mut self) -> Result<Term, Fault> {
        if self.word("not") {
            return Ok(Term::Not(Box::new(self.comparison()?)));
        }
        let left = self.sum()?;
        let signs = [
            ("<>", Sign::Unequal),
            ("<=", Sign::LessEqual),
            (">=", Sign::GreaterEqual),
            ("<", Sign::Less),
            (">", Sign::Greater),
            ("=", Sign::Equal),
        ];
        for (mark, sign) in signs {
            if self.take(mark) {
                return Ok(Self::pair(sign, left, self.sum()?));
            }
        }
        Ok(left)
    }

    fn sum(&mut self) -> Result<Term, Fault> {
        let mut left = self.product()?;
        loop {
            let sign = if self.take("+") {
                Sign::Add
            } else if self.take("-") {
                Sign::Subtract
            } else {
                return Ok(left);
            };
            left = Self::pair(sign, left, self.product()?);
        }
    }

    fn product(&mut self) -> Result<Term, Fault> {
        let mut left = self.range()?;
        loop {
            let sign = if self.take("*") {
                Sign::Multiply
            } else if self.take("/") {
                Sign::Divide
            } else {
                return Ok(left);
            };
            left = Self::pair(sign, left, self.range()?);
        }
    }

    fn range(&mut self) -> Result<Term, Fault> {
        let left = self.single()?;
        if self.take(":") {
            return Ok(Self::pair(Sign::Between, left, self.single()?));
        }
        Ok(left)
    }

    fn list(&mut self, end: &str) -> Result<Vec<Term>, Fault> {
        let mut output = Vec::new();
        if self.take(end) {
            return Ok(output);
        }
        loop {
            output.push(self.any()?);
            if self.take(end) {
                return Ok(output);
            }
            if !self.take(",") {
                return Err(wrong());
            }
        }
    }

    fn single(&mut self) -> Result<Term, Fault> {
        if self.take("-") {
            self.depth += 1;
            if self.depth > MAX_DEPTH {
                return Err(wrong());
            }
            let inner = self.single()?;
            self.depth -= 1;
            return Ok(Term::Negative(Box::new(inner)));
        }
        if self.take("{") {
            return self.list("}").map(Term::Set);
        }
        if self.take("(") {
            return self.list(")").map(Term::Tuple);
        }
        self.skip();
        if self.rest.starts_with(|own: char| own.is_ascii_digit()) {
            return self.number();
        }
        let first = self.part()?;
        if first.is_bare && self.take("(") {
            return Ok(Term::Call(first.text.to_lowercase(), self.list(")")?));
        }
        let mut parts = vec![first];
        while self.take(".") {
            parts.push(self.part()?);
        }
        Ok(Term::Path(parts))
    }

    fn number(&mut self) -> Result<Term, Fault> {
        let end = self
            .rest
            .find(|own: char| !own.is_ascii_digit() && own != '.')
            .unwrap_or(self.rest.len());
        let (own, rest) = self.rest.split_at(end);
        self.rest = rest;
        own.parse().map(Term::Number).map_err(|_| wrong())
    }

    fn part(&mut self) -> Result<Part, Fault> {
        self.skip();
        let is_key = self.take("&");
        if let Some(rest) = self.rest.strip_prefix('[') {
            let mut text = String::new();
            let mut letters = rest.char_indices().peekable();
            while let Some((at, letter)) = letters.next() {
                if letter != ']' {
                    text.push(letter);
                } else if letters.peek().is_some_and(|(_, next)| *next == ']') {
                    letters.next();
                    text.push(']');
                } else {
                    self.rest = &rest[at + 1..];
                    return Ok(Part {
                        text,
                        is_key,
                        is_bare: false,
                    });
                }
            }
            return Err(wrong());
        }
        let end = self
            .rest
            .find(|own: char| !own.is_alphanumeric() && own != '_')
            .unwrap_or(self.rest.len());
        // `&` без значения — ключ пустого члена.
        if end == 0 && !is_key {
            return Err(wrong());
        }
        let (own, rest) = self.rest.split_at(end);
        self.rest = rest;
        Ok(Part {
            text: own.to_owned(),
            is_key,
            is_bare: !is_key,
        })
    }
}
