//! Разбор выражения XPath 1.0.

use crate::XPathError;
use crate::lex::{Token, split};

const MAX_DEPTH: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    Ancestor,
    AncestorOrSelf,
    Attribute,
    Child,
    Descendant,
    DescendantOrSelf,
    Following,
    FollowingSibling,
    Namespace,
    Parent,
    Preceding,
    PrecedingSibling,
    Own,
}

impl Axis {
    fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "ancestor" => Self::Ancestor,
            "ancestor-or-self" => Self::AncestorOrSelf,
            "attribute" => Self::Attribute,
            "child" => Self::Child,
            "descendant" => Self::Descendant,
            "descendant-or-self" => Self::DescendantOrSelf,
            "following" => Self::Following,
            "following-sibling" => Self::FollowingSibling,
            "namespace" => Self::Namespace,
            "parent" => Self::Parent,
            "preceding" => Self::Preceding,
            "preceding-sibling" => Self::PrecedingSibling,
            "self" => Self::Own,
            _ => return None,
        })
    }

    /// Номера в предикате считаются от узла назад.
    pub fn is_reverse(self) -> bool {
        matches!(
            self,
            Self::Ancestor | Self::AncestorOrSelf | Self::Preceding | Self::PrecedingSibling
        )
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Test {
    /// Любой элемент или атрибут, `p:*` — только из пространства префикса.
    Any(Option<String>),
    Name(Option<String>, String),
    Node,
    Text,
    Comment,
    Instruction(Option<String>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    pub axis: Axis,
    pub test: Test,
    pub filters: Vec<Expr>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Or,
    And,
    Equal,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    Add,
    Subtract,
    Multiply,
    Divide,
    Remainder,
    Union,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Start {
    Context,
    Root,
    /// Выражение в скобках или вызов с отбором.
    Value(Box<Expr>, Vec<Expr>),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Number(f64),
    Text(String),
    Negate(Box<Expr>),
    Binary(Op, Box<Expr>, Box<Expr>),
    Call(String, Vec<Expr>),
    Path(Start, Vec<Step>),
}

/// Действия от слабых к сильным.
const LEVELS: [&[(&str, Op)]; 6] = [
    &[("or", Op::Or)],
    &[("and", Op::And)],
    &[("=", Op::Equal), ("!=", Op::NotEqual)],
    &[
        ("<", Op::Less),
        ("<=", Op::LessEqual),
        (">", Op::Greater),
        (">=", Op::GreaterEqual),
    ],
    &[("+", Op::Add), ("-", Op::Subtract)],
    &[
        ("*", Op::Multiply),
        ("div", Op::Divide),
        ("mod", Op::Remainder),
    ],
];

struct Parser {
    tokens: Vec<Token>,
    at: usize,
    depth: usize,
}

type Parsed<T> = Result<T, XPathError>;

pub fn parse(text: &str) -> Parsed<Expr> {
    let mut parser = Parser {
        tokens: split(text)?,
        at: 0,
        depth: 0,
    };
    let expr = parser.level(0)?;
    match parser.at == parser.tokens.len() {
        true => Ok(expr),
        false => Err(XPathError::Syntax),
    }
}

impl Parser {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.at)
    }

    fn sign(&self, offset: usize) -> Option<&'static str> {
        match self.tokens.get(self.at + offset) {
            Some(Token::Sign(sign)) => Some(sign),
            _ => None,
        }
    }

    fn eat(&mut self, sign: &str) -> bool {
        let found = self.sign(0) == Some(sign);
        self.at += usize::from(found);
        found
    }

    fn expect(&mut self, sign: &str) -> Parsed<()> {
        self.eat(sign).then_some(()).ok_or(XPathError::Syntax)
    }

    fn nested(&mut self) -> Parsed<Expr> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(XPathError::Syntax);
        }
        let expr = self.level(0)?;
        self.depth -= 1;
        Ok(expr)
    }

    fn level(&mut self, level: usize) -> Parsed<Expr> {
        let Some(known) = LEVELS.get(level) else {
            return self.unary();
        };
        let mut left = self.level(level + 1)?;
        while let Some((_, op)) = known.iter().find(|(sign, _)| self.sign(0) == Some(sign)) {
            self.at += 1;
            let right = self.level(level + 1)?;
            left = Expr::Binary(*op, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn unary(&mut self) -> Parsed<Expr> {
        let mut minuses = 0;
        while self.eat("-") {
            minuses += 1;
        }
        let mut expr = self.path()?;
        while self.eat("|") {
            let right = self.path()?;
            expr = Expr::Binary(Op::Union, Box::new(expr), Box::new(right));
        }
        // Два минуса возвращают число, но не исходный тип.
        for _ in 0..minuses.min(2 + minuses % 2) {
            expr = Expr::Negate(Box::new(expr));
        }
        Ok(expr)
    }

    fn path(&mut self) -> Parsed<Expr> {
        let is_open = self.sign(0) == Some("(");
        let is_call = self.sign(1) == Some("(")
            && matches!(self.peek(), Some(Token::Name(name)) if !is_node_type(name));
        let mut steps = Vec::new();
        let start = match self.peek() {
            Some(Token::Variable) => return Err(XPathError::Unknown),
            Some(Token::Number(_) | Token::Text(_)) => self.literal()?,
            Some(_) if is_open => {
                self.at += 1;
                let inner = self.nested()?;
                self.expect(")")?;
                inner
            }
            Some(_) if is_call => self.call()?,
            Some(Token::Sign("/")) => {
                self.at += 1;
                if self.starts_step() {
                    self.steps(&mut steps)?;
                }
                return Ok(Expr::Path(Start::Root, steps));
            }
            Some(Token::Sign("//")) => {
                self.at += 1;
                steps.push(any_below());
                self.steps(&mut steps)?;
                return Ok(Expr::Path(Start::Root, steps));
            }
            _ => {
                self.steps(&mut steps)?;
                return Ok(Expr::Path(Start::Context, steps));
            }
        };
        let filters = self.filters()?;
        if self.eat("//") {
            steps.push(any_below());
            self.steps(&mut steps)?;
        } else if self.eat("/") {
            self.steps(&mut steps)?;
        } else if filters.is_empty() {
            return Ok(start);
        }
        Ok(Expr::Path(Start::Value(Box::new(start), filters), steps))
    }

    fn literal(&mut self) -> Parsed<Expr> {
        let literal = match self.peek() {
            Some(Token::Number(number)) => Expr::Number(*number),
            Some(Token::Text(text)) => Expr::Text(text.clone()),
            _ => return Err(XPathError::Syntax),
        };
        self.at += 1;
        Ok(literal)
    }

    fn call(&mut self) -> Parsed<Expr> {
        let Some(Token::Name(name)) = self.peek().cloned() else {
            return Err(XPathError::Syntax);
        };
        self.at += 2;
        let mut arguments = Vec::new();
        if !self.eat(")") {
            loop {
                arguments.push(self.nested()?);
                if self.eat(")") {
                    break;
                }
                self.expect(",")?;
            }
        }
        Ok(Expr::Call(name, arguments))
    }

    fn starts_step(&self) -> bool {
        match self.peek() {
            Some(Token::Name(_) | Token::Star) => true,
            Some(Token::Sign(sign)) => matches!(*sign, "." | ".." | "@"),
            _ => false,
        }
    }

    fn steps(&mut self, steps: &mut Vec<Step>) -> Parsed<()> {
        loop {
            let step = self.step()?;
            steps.push(step);
            if self.eat("//") {
                steps.push(any_below());
            } else if !self.eat("/") {
                return Ok(());
            }
        }
    }

    fn step(&mut self) -> Parsed<Step> {
        let plain = |axis| Step {
            axis,
            test: Test::Node,
            filters: Vec::new(),
        };
        if self.eat(".") {
            return Ok(plain(Axis::Own));
        }
        if self.eat("..") {
            return Ok(plain(Axis::Parent));
        }
        let mut axis = Axis::Child;
        if self.eat("@") {
            axis = Axis::Attribute;
        } else if self.sign(1) == Some("::") {
            let Some(Token::Name(name)) = self.peek() else {
                return Err(XPathError::Syntax);
            };
            axis = Axis::parse(name).ok_or(XPathError::Syntax)?;
            self.at += 2;
        }
        let test = self.test()?;
        let filters = self.filters()?;
        Ok(Step {
            axis,
            test,
            filters,
        })
    }

    fn test(&mut self) -> Parsed<Test> {
        let token = self.peek().cloned();
        self.at += 1;
        let name = match token {
            Some(Token::Star) => return Ok(Test::Any(None)),
            Some(Token::Name(name)) => name,
            _ => return Err(XPathError::Syntax),
        };
        if is_node_type(&name) && self.eat("(") {
            let mut target = None;
            if let (true, Some(Token::Text(text))) =
                (name == "processing-instruction", self.peek().cloned())
            {
                target = Some(text);
                self.at += 1;
            }
            self.expect(")")?;
            return Ok(match name.as_str() {
                "text" => Test::Text,
                "comment" => Test::Comment,
                "node" => Test::Node,
                _ => Test::Instruction(target),
            });
        }
        Ok(match name.split_once(':') {
            Some((prefix, "*")) => Test::Any(Some(prefix.to_owned())),
            Some((prefix, local)) => Test::Name(Some(prefix.to_owned()), local.to_owned()),
            None => Test::Name(None, name),
        })
    }

    fn filters(&mut self) -> Parsed<Vec<Expr>> {
        let mut filters = Vec::new();
        while self.eat("[") {
            filters.push(self.nested()?);
            self.expect("]")?;
        }
        Ok(filters)
    }
}

fn is_node_type(name: &str) -> bool {
    matches!(name, "text" | "comment" | "node" | "processing-instruction")
}

/// Сокращение `//`.
fn any_below() -> Step {
    Step {
        axis: Axis::DescendantOrSelf,
        test: Test::Node,
        filters: Vec::new(),
    }
}
