//! Выражения.

use ro_i18n::Phrase;

use super::parser::{Parsed, Parser};
use super::{Argument, Binary, Expr, Mark, Name, Unary};
use crate::TokenKind;
use crate::value::parse_date;

/// Сила связи: чем больше, тем раньше считается.
const NOT: u8 = 6;
const COMPARE: u8 = 7;
const MINUS: u8 = 13;

impl Parser<'_> {
    pub(super) fn expression(&mut self) -> Parsed<Expr> {
        self.nested(|own| own.binary(0))
    }

    fn operator(&self) -> Option<(Binary, u8)> {
        Some(match self.kind()? {
            TokenKind::Sign => match self.word() {
                "^" => (Binary::Power, 14),
                "*" => (Binary::Multiply, 12),
                "/" => (Binary::Divide, 12),
                "\\" => (Binary::Whole, 11),
                "+" => (Binary::Add, 9),
                "-" => (Binary::Subtract, 9),
                "&" => (Binary::Join, 8),
                "=" => (Binary::Equal, COMPARE),
                "<>" => (Binary::NotEqual, COMPARE),
                "<" => (Binary::Less, COMPARE),
                "<=" => (Binary::LessEqual, COMPARE),
                ">" => (Binary::Greater, COMPARE),
                ">=" => (Binary::GreaterEqual, COMPARE),
                _ => return None,
            },
            TokenKind::Word => match self.word().to_ascii_lowercase().as_str() {
                "mod" => (Binary::Mod, 10),
                "like" => (Binary::Like, COMPARE),
                "is" => (Binary::Is, COMPARE),
                "and" => (Binary::And, 5),
                "or" => (Binary::Or, 4),
                "xor" => (Binary::Xor, 3),
                "eqv" => (Binary::Eqv, 2),
                "imp" => (Binary::Imp, 1),
                _ => return None,
            },
            _ => return None,
        })
    }

    fn binary(&mut self, least: u8) -> Parsed<Expr> {
        let mut left = self.unary()?;
        while let Some((kind, power)) = self.operator().filter(|(_, power)| *power >= least) {
            self.at += 1;
            // Действия одной силы считаются слева направо.
            let right = self.nested(|own| own.binary(power + 1))?;
            left = Expr::Binary(kind, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn unary(&mut self) -> Parsed<Expr> {
        let (kind, power) = if self.take_sign("-") {
            (Unary::Minus, MINUS)
        } else if self.take("not") {
            (Unary::Not, NOT)
        } else if self.take_sign("+") {
            return self.nested(|own| own.binary(MINUS));
        } else {
            return self.primary();
        };
        let inner = self.nested(|own| own.binary(power))?;
        Ok(Expr::Unary(kind, Box::new(inner)))
    }

    fn primary(&mut self) -> Parsed<Expr> {
        let word = self.word();
        let Some(kind) = self.kind() else {
            return self.unexpected();
        };
        let expr = match kind {
            TokenKind::Number => {
                self.at += 1;
                return number(word).map_or_else(
                    || {
                        self.at -= 1;
                        self.fail(Phrase::new("неверное число", "invalid number"))
                    },
                    Ok,
                );
            }
            TokenKind::Text => {
                self.at += 1;
                let text = word[1..word.len() - 1].replace("\"\"", "\"");
                return Ok(Expr::Text(text.into()));
            }
            TokenKind::Date => {
                // В коде дата всегда записана по-американски.
                let Some(date) = parse_date(word.trim_matches('#'), true) else {
                    return self.fail(Phrase::new("неверная дата", "invalid date"));
                };
                self.at += 1;
                return Ok(Expr::Date(date));
            }
            TokenKind::Bracketed => {
                self.at += 1;
                Expr::Bracketed(word[1..word.len() - 1].into())
            }
            TokenKind::Sign if word == "(" => {
                self.at += 1;
                let inner = self.expression()?;
                self.expect_sign(")")?;
                Expr::Group(Box::new(inner))
            }
            // Обращение к объекту ближайшего With.
            TokenKind::Sign if word == "." || word == "!" => Expr::With,
            TokenKind::Word => match self.special()? {
                Some(expr) => expr,
                None => Expr::Name(self.name()?.0),
            },
            _ => return self.unexpected(),
        };
        self.postfix(expr)
    }

    /// Слова языка, с которых начинается выражение.
    fn special(&mut self) -> Parsed<Option<Expr>> {
        let expr = match self.word().to_ascii_lowercase().as_str() {
            "true" => Expr::True,
            "false" => Expr::False,
            "empty" => Expr::Empty,
            "null" => Expr::Null,
            "nothing" => Expr::Nothing,
            "me" => Expr::Me,
            "new" => {
                self.at += 1;
                return Ok(Some(Expr::New(self.type_name()?)));
            }
            "typeof" => {
                self.at += 1;
                // Слово `Is` здесь часть записи, а не сравнение.
                let inner = self.nested(|own| own.binary(COMPARE + 1))?;
                self.expect("is")?;
                let name = self.type_name()?;
                return Ok(Some(Expr::TypeOf(Box::new(inner), name)));
            }
            "addressof" => {
                self.at += 1;
                return Ok(Some(Expr::AddressOf(self.type_name()?)));
            }
            _ => return Ok(None),
        };
        self.at += 1;
        Ok(Some(expr))
    }

    /// Последняя часть имени через точку.
    pub(super) fn type_name(&mut self) -> Parsed<Name> {
        let mut name = self.name()?.0;
        while self.is_sign(".") {
            self.at += 1;
            name = self.name()?.0;
        }
        Ok(name)
    }

    /// Знак сравнения на текущем месте.
    pub(super) fn comparison(&self) -> Option<Binary> {
        let (kind, power) = self.operator()?;
        let is_sign = self.kind() == Some(TokenKind::Sign);
        (is_sign && power == COMPARE).then_some(kind)
    }

    /// То, чему присваивают или что вызывают. С `stops` скобка после пробела
    /// остаётся аргументом вызова.
    pub(super) fn target(&mut self, stops: bool) -> Parsed<Expr> {
        let word = self.word();
        let head = match self.kind() {
            Some(TokenKind::Sign) if word == "." || word == "!" => Expr::With,
            Some(TokenKind::Bracketed) => {
                self.at += 1;
                Expr::Bracketed(word[1..word.len() - 1].into())
            }
            Some(TokenKind::Word) if self.take("me") => Expr::Me,
            _ => Expr::Name(self.name()?.0),
        };
        self.chain(head, stops)
    }

    fn postfix(&mut self, expr: Expr) -> Parsed<Expr> {
        self.chain(expr, false)
    }

    /// Члены, индексы и вызовы после первой части.
    fn chain(&mut self, mut expr: Expr, stops: bool) -> Parsed<Expr> {
        loop {
            if self.is_sign("(") && !(stops && self.has_space()) {
                expr = Expr::Call(Box::new(expr), self.parentheses()?);
            } else if self.is_sign(".") && (!self.has_space() || expr == Expr::With) {
                self.at += 1;
                let name = self.name()?.0;
                expr = Expr::Member(Box::new(expr), name);
            } else if self.is_sign("!") && (!self.has_space() || expr == Expr::With) {
                self.at += 1;
                let title = self.title();
                self.name()?;
                expr = Expr::Bang(Box::new(expr), title);
            } else {
                return match expr {
                    Expr::With => self.unexpected(),
                    expr => Ok(expr),
                };
            }
        }
    }

    pub(super) fn parentheses(&mut self) -> Parsed<Vec<Argument>> {
        self.expect_sign("(")?;
        if self.take_sign(")") {
            return Ok(Vec::new());
        }
        let arguments = self.arguments()?;
        self.expect_sign(")")?;
        Ok(arguments)
    }

    /// Аргументы через запятую. Пропущенный остаётся пустым.
    pub(super) fn arguments(&mut self) -> Parsed<Vec<Argument>> {
        self.nested(|own| own.list(Self::argument))
    }

    fn argument(&mut self) -> Parsed<Argument> {
        if self.is_end() || self.is_sign(",") || self.is_sign(")") {
            return Ok(Argument {
                name: None,
                value: None,
            });
        }
        let mut name = None;
        if self.kind() == Some(TokenKind::Word) && self.word_at(self.at + 1) == ":=" {
            name = Some(self.name()?.0);
            self.at += 1;
        }
        // Способ передачи внешним функциям на значение не влияет.
        let _ = self.take("byval");
        let value = Some(self.expression()?);
        Ok(Argument { name, value })
    }
}

/// Число: `12`, `&HFF`, `1.5E3#`.
fn number(word: &str) -> Option<Expr> {
    let digits = word.trim_end_matches(['%', '&', '!', '#', '@', '^']);
    let mark = match &word[digits.len()..] {
        "" => Mark::None,
        "%" => Mark::Integer,
        "&" => Mark::Long,
        "^" => Mark::Huge,
        "!" => Mark::Single,
        "#" => Mark::Double,
        _ => Mark::Currency,
    };
    let lower = digits.to_ascii_lowercase();
    let radix = |text: &str, radix| {
        let value = u64::from_str_radix(text, radix).ok()?;
        // Старший бит означает минус: &HFFFF — это -1.
        let value = match mark {
            Mark::Huge => value.cast_signed(),
            Mark::Long => i64::from(u32::try_from(value).ok()?.cast_signed()),
            _ => match u16::try_from(value) {
                Ok(short) => i64::from(short.cast_signed()),
                Err(_) => i64::from(u32::try_from(value).ok()?.cast_signed()),
            },
        };
        Some(Expr::Whole(value, mark))
    };
    if let Some(own) = lower.strip_prefix("&h") {
        return radix(own, 16);
    }
    if let Some(own) = lower.strip_prefix("&o") {
        return radix(own, 8);
    }
    let is_whole = matches!(mark, Mark::None | Mark::Integer | Mark::Long | Mark::Huge);
    // Знак минуса сюда не попадает, поэтому `parse` берёт только цифры.
    if is_whole && let Ok(value) = lower.parse::<i64>() {
        return Some(Expr::Whole(value, mark));
    }
    let value: f64 = lower.replace('d', "e").parse().ok()?;
    value.is_finite().then_some(Expr::Number(value, mark))
}
