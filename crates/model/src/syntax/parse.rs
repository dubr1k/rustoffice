use std::sync::Arc;

use super::ast::{Expr, Operator, OrderBy, Query};
use super::lex::{Kind, Token, tokens, wrong};
use crate::fault::Fault;

const MAX_DEPTH: usize = 128;

struct Parser<'a> {
    source: &'a str,
    tokens: Vec<Token>,
    at: usize,
    depth: usize,
}

type Parsed = Result<Expr, Fault>;

fn parser(source: &str) -> Result<Parser<'_>, Fault> {
    Ok(Parser {
        source,
        tokens: tokens(source)?,
        at: 0,
        depth: 0,
    })
}

/// Формула меры или столбца. Знак равенства в начале необязателен.
pub fn expression(source: &str) -> Parsed {
    let mut parser = parser(source)?;
    parser.take("=");
    let expr = parser.expression()?;
    parser.finish()?;
    Ok(expr)
}

/// Запрос с `EVALUATE` или одно табличное выражение.
pub fn query(source: &str) -> Result<Query, Fault> {
    let mut parser = parser(source)?;
    let (mut measures, mut variables) = (Vec::new(), Vec::new());
    if parser.word("DEFINE") {
        loop {
            if parser.word("MEASURE") {
                let (Kind::Name(table) | Kind::Table(table)) = parser.kind().clone() else {
                    return Err(parser.unexpected());
                };
                parser.step();
                let Kind::Column(name) = parser.kind().clone() else {
                    return Err(parser.unexpected());
                };
                parser.step();
                parser.expect("=")?;
                measures.push((table, name, parser.expression()?));
            } else if parser.word("VAR") {
                variables.push(parser.variable()?);
            } else {
                break;
            }
        }
    }
    parser.word("EVALUATE");
    let table = parser.expression()?;
    let mut order = Vec::new();
    if parser.word("ORDER") {
        if !parser.word("BY") {
            return Err(parser.unexpected());
        }
        loop {
            let value = parser.expression()?;
            let is_descending = parser.word("DESC");
            if !is_descending {
                parser.word("ASC");
            }
            order.push(OrderBy {
                value,
                is_descending,
            });
            if !(parser.take(",") || parser.take(";")) {
                break;
            }
        }
    }
    parser.finish()?;
    Ok(Query {
        measures,
        variables,
        table,
        order,
    })
}

impl Parser<'_> {
    fn kind(&self) -> &Kind {
        &self.tokens[self.at].kind
    }

    fn next(&self) -> &Kind {
        &self.tokens[(self.at + 1).min(self.tokens.len() - 1)].kind
    }

    fn step(&mut self) {
        if self.at + 1 < self.tokens.len() {
            self.at += 1;
        }
    }

    fn take(&mut self, sign: &'static str) -> bool {
        let found = *self.kind() == Kind::Sign(sign);
        if found {
            self.step();
        }
        found
    }

    fn is_word(&self, word: &str) -> bool {
        matches!(self.kind(), Kind::Name(name) if name.eq_ignore_ascii_case(word))
    }

    fn word(&mut self, word: &str) -> bool {
        let found = self.is_word(word);
        if found {
            self.step();
        }
        found
    }

    fn expect(&mut self, sign: &'static str) -> Result<(), Fault> {
        if self.take(sign) {
            return Ok(());
        }
        let at = self.tokens[self.at].start;
        Err(wrong(
            self.source,
            at,
            &format!("ожидается {sign}"),
            &format!("expected {sign}"),
        ))
    }

    fn unexpected(&self) -> Fault {
        let at = self.tokens[self.at].start;
        if *self.kind() == Kind::End {
            return wrong(
                self.source,
                at,
                "выражение не закончено",
                "the expression is incomplete",
            );
        }
        let text: String = self.source[at..]
            .chars()
            .take_while(|letter| !letter.is_whitespace())
            .take(24)
            .collect();
        wrong(
            self.source,
            at,
            &format!("лишнее: {text}"),
            &format!("unexpected: {text}"),
        )
    }

    fn finish(&self) -> Result<(), Fault> {
        if *self.kind() == Kind::End {
            Ok(())
        } else {
            Err(self.unexpected())
        }
    }

    fn variable(&mut self) -> Result<(Arc<str>, Expr), Fault> {
        let Kind::Name(name) = self.kind().clone() else {
            return Err(self.unexpected());
        };
        self.step();
        self.expect("=")?;
        Ok((name, self.expression()?))
    }

    fn expression(&mut self) -> Parsed {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(wrong(
                self.source,
                self.tokens[self.at].start,
                "выражение вложено слишком глубоко",
                "the expression is nested too deeply",
            ));
        }
        let result = if self.is_word("VAR") {
            let mut variables = Vec::new();
            while self.word("VAR") {
                variables.push(self.variable()?);
            }
            if !self.word("RETURN") {
                return Err(self.unexpected());
            }
            Expr::Variables(variables, self.expression()?.into())
        } else {
            self.level(0)?
        };
        self.depth -= 1;
        Ok(result)
    }

    fn operator(&self, level: usize) -> Option<Operator> {
        let Kind::Sign(sign) = self.kind() else {
            return None;
        };
        let (own, operator) = match *sign {
            "||" => (0, Operator::Or),
            "&&" => (1, Operator::And),
            "=" => (3, Operator::Equal),
            "==" => (3, Operator::Identical),
            "<>" => (3, Operator::NotEqual),
            "<" => (3, Operator::Less),
            "<=" => (3, Operator::LessEqual),
            ">" => (3, Operator::Greater),
            ">=" => (3, Operator::GreaterEqual),
            "&" => (4, Operator::Join),
            "+" => (5, Operator::Add),
            "-" => (5, Operator::Subtract),
            "*" => (6, Operator::Multiply),
            "/" => (6, Operator::Divide),
            _ => return None,
        };
        (own == level).then_some(operator)
    }

    /// Уровни: `||`, `&&`, `NOT`, сравнение и `IN`, `&`, сложение, умножение.
    fn level(&mut self, level: usize) -> Parsed {
        if level == 7 {
            return self.signed();
        }
        if level == 2 {
            // `NOT (x)` со скобкой — та же операция, что и без неё.
            if self.word("NOT") {
                return Ok(Expr::Not(self.level(2)?.into()));
            }
            return self.level(3);
        }
        let mut left = self.level(level + 1)?;
        loop {
            if level == 3 && self.word("IN") {
                left = Expr::In(left.into(), self.level(4)?.into());
            } else if level == 3
                && self.is_word("NOT")
                && matches!(self.next(), Kind::Name(name) if name.eq_ignore_ascii_case("IN"))
            {
                self.step();
                self.step();
                left = Expr::Not(Expr::In(left.into(), self.level(4)?.into()).into());
            } else if let Some(operator) = self.operator(level) {
                self.step();
                left = Expr::Binary(operator, left.into(), self.level(level + 1)?.into());
            } else {
                return Ok(left);
            }
        }
    }

    /// Знак слабее степени: `-2^2` равно −4.
    fn signed(&mut self) -> Parsed {
        if self.take("-") {
            return Ok(match self.signed()? {
                Expr::Number(number) => Expr::Number(-number),
                other => Expr::Negative(other.into()),
            });
        }
        if self.take("+") {
            return self.signed();
        }
        let mut base = self.primary()?;
        while self.take("^") {
            let is_negative = self.take("-");
            let power = self.primary()?;
            let power = if is_negative {
                Expr::Negative(power.into())
            } else {
                power
            };
            base = Expr::Binary(Operator::Power, base.into(), power.into());
        }
        Ok(base)
    }

    fn primary(&mut self) -> Parsed {
        let kind = self.kind().clone();
        match kind {
            Kind::Number(number) => {
                self.step();
                Ok(Expr::Number(number))
            }
            Kind::Text(text) => {
                self.step();
                Ok(Expr::Text(text))
            }
            Kind::Column(name) => {
                self.step();
                Ok(Expr::Column(None, name))
            }
            Kind::Table(table) => {
                self.step();
                if let Kind::Column(name) = self.kind().clone() {
                    self.step();
                    return Ok(Expr::Column(Some(table), name));
                }
                Ok(Expr::Table(table))
            }
            Kind::Name(name) => {
                self.step();
                match self.kind().clone() {
                    Kind::Column(column) => {
                        self.step();
                        Ok(Expr::Column(Some(name), column))
                    }
                    Kind::Sign("(") => {
                        self.step();
                        let arguments = self.arguments()?;
                        Ok(Expr::Call(name.to_uppercase().into(), arguments))
                    }
                    _ => Ok(Expr::Name(name)),
                }
            }
            Kind::Sign("(") => {
                self.step();
                let first = self.expression()?;
                if self.take(")") {
                    return Ok(first);
                }
                let mut items = vec![first];
                while self.take(",") || self.take(";") {
                    items.push(self.expression()?);
                }
                self.expect(")")?;
                Ok(Expr::Tuple(items))
            }
            Kind::Sign("{") => {
                self.step();
                let mut items = Vec::new();
                while !self.take("}") {
                    if !items.is_empty() && !self.take(";") {
                        self.expect(",")?;
                    }
                    items.push(self.expression()?);
                }
                Ok(Expr::Rows(items))
            }
            _ => Err(self.unexpected()),
        }
    }

    /// Пропущенный аргумент: `RANKX(T, [M], , ASC)`.
    fn arguments(&mut self) -> Result<Vec<Option<Expr>>, Fault> {
        let mut output = Vec::new();
        if self.take(")") {
            return Ok(output);
        }
        loop {
            let is_empty = matches!(self.kind(), Kind::Sign("," | ";" | ")"));
            output.push(if is_empty {
                None
            } else {
                Some(self.expression()?)
            });
            if self.take(")") {
                return Ok(output);
            }
            if !self.take(";") {
                self.expect(",")?;
            }
        }
    }
}
