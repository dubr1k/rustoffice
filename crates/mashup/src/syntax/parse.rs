use std::sync::Arc;

use super::ast::{Binary, Expr, FieldType, Item, Lambda, Parameter, TypeExpr, Unary};
use super::lex::{Kind, Token, tokens};
use crate::fault::Fault;

/// Глубже вложенные выражения не разбираем: стек ограничен.
const MAX_DEPTH: usize = 200;

/// Имена, с которых после `type` начинается встроенный тип.
const TYPES: [&str; 18] = [
    "action",
    "any",
    "anynonnull",
    "binary",
    "date",
    "datetime",
    "datetimezone",
    "duration",
    "function",
    "list",
    "logical",
    "none",
    "number",
    "record",
    "table",
    "text",
    "time",
    "type",
];

pub fn parse(source: &str) -> Result<Expr, Fault> {
    let mut parser = Parser {
        source,
        tokens: tokens(source)?,
        at: 0,
        depth: 0,
    };
    let expr = parser.expression()?;
    if *parser.kind() != Kind::End {
        return Err(parser.unexpected());
    }
    Ok(expr)
}

struct Parser<'a> {
    source: &'a str,
    tokens: Vec<Token>,
    at: usize,
    depth: usize,
}

type Parsed = Result<Expr, Fault>;

impl Parser<'_> {
    fn kind(&self) -> &Kind {
        &self.tokens[self.at].kind
    }

    fn ahead(&self, count: usize) -> &Kind {
        let last = self.tokens.len() - 1;
        &self.tokens[(self.at + count).min(last)].kind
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

    fn word(&mut self, word: &'static str) -> bool {
        let found = *self.kind() == Kind::Word(word);
        if found {
            self.step();
        }
        found
    }

    fn error(&self, russian: &str, english: &str) -> Fault {
        Fault::syntax(self.tokens[self.at].start, self.source, russian, english)
    }

    fn unexpected(&self) -> Fault {
        let token = &self.tokens[self.at];
        if token.kind == Kind::End {
            return self.error("выражение не закончено", "the expression is incomplete");
        }
        let text = &self.source[token.start..token.end];
        self.error(&format!("лишнее: {text}"), &format!("unexpected: {text}"))
    }

    fn expect(&mut self, sign: &'static str) -> Result<(), Fault> {
        if self.take(sign) {
            return Ok(());
        }
        Err(self.error(&format!("ожидается {sign}"), &format!("expected {sign}")))
    }

    fn expect_word(&mut self, word: &'static str) -> Result<(), Fault> {
        if self.word(word) {
            return Ok(());
        }
        Err(self.error(&format!("ожидается {word}"), &format!("expected {word}")))
    }

    fn expression(&mut self) -> Parsed {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(self.error(
                "выражение вложено слишком глубоко",
                "the expression is nested too deeply",
            ));
        }
        let result = self.any_expression();
        self.depth -= 1;
        result
    }

    fn any_expression(&mut self) -> Parsed {
        match self.kind() {
            Kind::Word("let") => self.let_expression(),
            Kind::Word("if") => {
                self.step();
                let test = self.expression()?;
                self.expect_word("then")?;
                let yes = self.expression()?;
                self.expect_word("else")?;
                let no = self.expression()?;
                Ok(Expr::If(test.into(), yes.into(), no.into()))
            }
            Kind::Word("each") => {
                self.step();
                let body = self.expression()?;
                Ok(Expr::Function(Arc::new(Lambda {
                    parameters: vec![Parameter {
                        name: "_".into(),
                        is_optional: false,
                        kind: None,
                    }],
                    result: None,
                    body,
                })))
            }
            Kind::Word("error") => {
                self.step();
                Ok(Expr::Error(self.expression()?.into()))
            }
            Kind::Word("try") => {
                self.step();
                let body = self.expression()?.into();
                let (mut otherwise, mut catch) = (None, None);
                if self.word("otherwise") {
                    otherwise = Some(self.expression()?.into());
                } else if self.word("catch") {
                    catch = Some(self.expression()?.into());
                }
                Ok(Expr::Try {
                    body,
                    otherwise,
                    catch,
                })
            }
            Kind::Sign("(") if self.is_function() => self.function(),
            _ => self.operators(0),
        }
    }

    fn let_expression(&mut self) -> Parsed {
        self.step();
        let mut variables = Vec::new();
        loop {
            let name = match self.kind() {
                Kind::Name(name) | Kind::Quoted(name) => name.clone(),
                _ => return Err(self.error("ожидается имя шага", "expected a step name")),
            };
            self.step();
            self.expect("=")?;
            variables.push((name, self.expression()?));
            if !self.take(",") {
                break;
            }
        }
        self.expect_word("in")?;
        Ok(Expr::Let(variables.into(), self.expression()?.into()))
    }

    /// За парной скобкой стоит `=>` или `as тип =>`.
    fn is_function(&self) -> bool {
        let mut depth = 0;
        let mut at = self.at;
        loop {
            match &self.tokens[at].kind {
                Kind::Sign("(" | "[" | "{") => depth += 1,
                Kind::Sign(")" | "]" | "}") => depth -= 1,
                Kind::End => return false,
                _ => {}
            }
            at += 1;
            if depth == 0 {
                break;
            }
        }
        let kind = |at: usize| self.tokens.get(at).map(|token| &token.kind);
        if kind(at) == Some(&Kind::Word("as")) {
            at += 1;
            if matches!(kind(at), Some(Kind::Name(name)) if &**name == "nullable") {
                at += 1;
            }
            at += 1;
        }
        kind(at) == Some(&Kind::Sign("=>"))
    }

    fn function(&mut self) -> Parsed {
        self.expect("(")?;
        let mut parameters: Vec<Parameter> = Vec::new();
        while !self.take(")") {
            if !parameters.is_empty() {
                self.expect(",")?;
            }
            let is_optional = matches!(self.kind(), Kind::Name(name) if &**name == "optional")
                && matches!(self.ahead(1), Kind::Name(_) | Kind::Quoted(_));
            if is_optional {
                self.step();
            }
            let name = match self.kind() {
                Kind::Name(name) | Kind::Quoted(name) => name.clone(),
                _ => return Err(self.error("ожидается параметр", "expected a parameter")),
            };
            self.step();
            let kind = if self.word("as") {
                Some(self.short_type()?)
            } else {
                None
            };
            if !is_optional && parameters.last().is_some_and(|last| last.is_optional) {
                return Err(self.error(
                    "после необязательного параметра нужен optional",
                    "required parameters must precede optional ones",
                ));
            }
            parameters.push(Parameter {
                name,
                is_optional,
                kind,
            });
        }
        let result = if self.word("as") {
            Some(self.short_type()?)
        } else {
            None
        };
        self.expect("=>")?;
        let body = self.expression()?;
        Ok(Expr::Function(Arc::new(Lambda {
            parameters,
            result,
            body,
        })))
    }

    fn binary(&self, level: usize) -> Option<Binary> {
        let sign = match self.kind() {
            Kind::Word(word) => *word,
            Kind::Sign(sign) => *sign,
            _ => return None,
        };
        let (own, operator) = match sign {
            "??" => (0, Binary::Coalesce),
            "or" => (1, Binary::Or),
            "and" => (2, Binary::And),
            "=" => (5, Binary::Equal),
            "<>" => (5, Binary::NotEqual),
            "<" => (6, Binary::Less),
            "<=" => (6, Binary::LessEqual),
            ">" => (6, Binary::Greater),
            ">=" => (6, Binary::GreaterEqual),
            "+" => (7, Binary::Add),
            "-" => (7, Binary::Subtract),
            "&" => (7, Binary::Join),
            "*" => (8, Binary::Multiply),
            "/" => (8, Binary::Divide),
            _ => return None,
        };
        (own == level).then_some(operator)
    }

    /// Уровни: `??`, `or`, `and`, `is`, `as`, равенство, сравнение, сложение,
    /// умножение, `meta`.
    fn operators(&mut self, level: usize) -> Parsed {
        if level == 9 {
            let left = self.unary()?;
            if self.word("meta") {
                let right = self.unary()?;
                return Ok(Expr::Meta(left.into(), right.into()));
            }
            return Ok(left);
        }
        let mut left = self.operators(level + 1)?;
        loop {
            if level == 3 && self.word("is") {
                left = Expr::Is(left.into(), self.short_type()?);
            } else if level == 4 && self.word("as") {
                left = Expr::As(left.into(), self.short_type()?);
            } else if let Some(operator) = self.binary(level) {
                self.step();
                let right = match self.kind() {
                    // `a & each …` и `x and if …` тоже допустимы.
                    Kind::Word("let" | "if" | "each" | "error" | "try") => self.expression()?,
                    Kind::Sign("(") if self.is_function() => self.function()?,
                    _ => self.operators(level + 1)?,
                };
                left = Expr::Binary(operator, left.into(), right.into());
            } else {
                return Ok(left);
            }
        }
    }

    fn unary(&mut self) -> Parsed {
        let operator = match self.kind() {
            Kind::Sign("+") => Unary::Plus,
            Kind::Sign("-") => Unary::Minus,
            Kind::Word("not") => Unary::Not,
            Kind::Word("type") => {
                self.step();
                return Ok(Expr::Type(self.full_type()?));
            }
            _ => return self.postfix(),
        };
        self.step();
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(self.unexpected());
        }
        let value = self.unary()?;
        self.depth -= 1;
        Ok(match (operator, value) {
            (Unary::Minus, Expr::Number(number)) => Expr::Number(-number),
            (operator, value) => Expr::Unary(operator, value.into()),
        })
    }

    fn postfix(&mut self) -> Parsed {
        let mut target = self.primary()?;
        loop {
            match self.kind() {
                Kind::Sign("(") => {
                    self.step();
                    let mut arguments = Vec::new();
                    while !self.take(")") {
                        if !arguments.is_empty() {
                            self.expect(",")?;
                        }
                        arguments.push(self.expression()?);
                    }
                    target = Expr::Call(target.into(), arguments);
                }
                Kind::Sign("{") => {
                    self.step();
                    let index = self.expression()?.into();
                    self.expect("}")?;
                    target = Expr::Index {
                        target: target.into(),
                        index,
                        is_optional: self.take("?"),
                    };
                }
                Kind::Sign("[") => target = self.selection(target)?,
                _ => return Ok(target),
            }
        }
    }

    /// `[поле]` или `[[A],[B]]` после выражения.
    fn selection(&mut self, target: Expr) -> Parsed {
        self.expect("[")?;
        if *self.kind() == Kind::Sign("[") {
            let mut names = Vec::new();
            loop {
                self.expect("[")?;
                names.push(self.field_name()?);
                self.expect("]")?;
                if !self.take(",") {
                    break;
                }
            }
            self.expect("]")?;
            return Ok(Expr::Project {
                target: target.into(),
                names,
                is_optional: self.take("?"),
            });
        }
        let name = self.field_name()?;
        self.expect("]")?;
        Ok(Expr::Field {
            target: target.into(),
            name,
            is_optional: self.take("?"),
        })
    }

    /// Имя поля может содержать пробелы: `[Дата заказа]`.
    fn field_name(&mut self) -> Result<Arc<str>, Fault> {
        if let Kind::Quoted(name) = self.kind() {
            let name = name.clone();
            self.step();
            return Ok(name);
        }
        let first = self.at;
        while matches!(self.kind(), Kind::Name(_) | Kind::Word(_) | Kind::Number(_))
            || (self.at > first
                && matches!(self.kind(), Kind::Sign("." | "%"))
                && self.tokens[self.at].start == self.tokens[self.at - 1].end)
        {
            self.step();
        }
        if self.at == first {
            return Err(self.error("ожидается имя поля", "expected a field name"));
        }
        let range = self.tokens[first].start..self.tokens[self.at - 1].end;
        Ok(self.source[range].into())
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
            Kind::Word("null") => {
                self.step();
                Ok(Expr::Null)
            }
            Kind::Word(word @ ("true" | "false")) => {
                self.step();
                Ok(Expr::Logical(word == "true"))
            }
            Kind::Name(name) | Kind::Quoted(name) => {
                self.step();
                Ok(Expr::Name(name))
            }
            Kind::Sign("@") => {
                self.step();
                match self.kind().clone() {
                    Kind::Name(name) | Kind::Quoted(name) => {
                        self.step();
                        Ok(Expr::Name(name))
                    }
                    _ => Err(self.error("после @ ожидается имя", "expected a name after @")),
                }
            }
            Kind::Sign("...") => {
                self.step();
                Ok(Expr::Ellipsis)
            }
            Kind::Sign("(") => {
                self.step();
                let inner = self.expression()?;
                self.expect(")")?;
                Ok(inner)
            }
            Kind::Sign("{") => self.list(),
            Kind::Sign("[") => self.record_or_field(),
            _ => Err(self.unexpected()),
        }
    }

    fn list(&mut self) -> Parsed {
        self.expect("{")?;
        let mut items = Vec::new();
        while !self.take("}") {
            if !items.is_empty() {
                self.expect(",")?;
            }
            let first = self.expression()?;
            items.push(if self.take("..") {
                Item::Range(first, self.expression()?)
            } else {
                Item::One(first)
            });
        }
        Ok(Expr::List(items))
    }

    fn record_or_field(&mut self) -> Parsed {
        let start = self.at;
        self.expect("[")?;
        if self.take("]") {
            return Ok(Expr::Record(Arc::new([])));
        }
        let implicit = || Expr::Name("_".into());
        if *self.kind() == Kind::Sign("[") {
            self.at = start;
            return self.selection(implicit());
        }
        self.field_name()?;
        if *self.kind() != Kind::Sign("=") {
            self.at = start;
            return self.selection(implicit());
        }
        self.at = start + 1;
        let mut fields: Vec<(Arc<str>, Expr)> = Vec::new();
        loop {
            let name = self.field_name()?;
            if fields.iter().any(|(own, _)| *own == name) {
                return Err(self.error(
                    &format!("поле {name} задано дважды"),
                    &format!("field {name} is defined twice"),
                ));
            }
            self.expect("=")?;
            fields.push((name, self.expression()?));
            if !self.take(",") {
                break;
            }
        }
        self.expect("]")?;
        Ok(Expr::Record(fields.into()))
    }

    /// Тип после `as` и `is`: встроенное имя, возможно с `nullable`.
    fn short_type(&mut self) -> Result<TypeExpr, Fault> {
        if matches!(self.kind(), Kind::Name(name) if &**name == "nullable") {
            self.step();
            return Ok(TypeExpr::Nullable(self.short_type()?.into()));
        }
        match self.kind().clone() {
            Kind::Word(word @ ("null" | "type")) => {
                self.step();
                Ok(TypeExpr::Named(word.into()))
            }
            Kind::Name(name) if TYPES.contains(&&*name) => {
                self.step();
                Ok(TypeExpr::Named(name))
            }
            Kind::Name(_) => Ok(TypeExpr::Value(self.postfix()?.into())),
            _ => Err(self.error("ожидается тип", "expected a type")),
        }
    }

    fn full_type(&mut self) -> Result<TypeExpr, Fault> {
        match self.kind().clone() {
            Kind::Sign("{") => {
                self.step();
                let item = self.full_type()?;
                self.expect("}")?;
                Ok(TypeExpr::List(item.into()))
            }
            Kind::Sign("[") => {
                let (fields, is_open) = self.field_types()?;
                Ok(TypeExpr::Record { fields, is_open })
            }
            Kind::Sign("(") => {
                self.step();
                let inner = self.expression()?;
                self.expect(")")?;
                Ok(TypeExpr::Value(inner.into()))
            }
            Kind::Name(name) if &*name == "nullable" => {
                self.step();
                Ok(TypeExpr::Nullable(self.full_type()?.into()))
            }
            Kind::Name(name) if &*name == "table" => {
                self.step();
                match self.kind() {
                    Kind::Sign("[") => Ok(TypeExpr::Table(self.field_types()?.0)),
                    _ => Ok(TypeExpr::Named(name)),
                }
            }
            Kind::Name(name) if &*name == "function" => {
                self.step();
                if *self.kind() == Kind::Sign("(") {
                    let parameters = self.parameter_types()?;
                    self.expect_word("as")?;
                    let result = self.full_type()?;
                    return Ok(TypeExpr::Function(Some(Box::new((parameters, result)))));
                }
                Ok(TypeExpr::Function(None))
            }
            Kind::Word("type") => {
                self.step();
                Ok(TypeExpr::Named("type".into()))
            }
            _ => self.short_type(),
        }
    }

    /// `(x as number, optional y as text)` в типе функции.
    fn parameter_types(&mut self) -> Result<Vec<FieldType>, Fault> {
        self.expect("(")?;
        let mut output: Vec<FieldType> = Vec::new();
        while !self.take(")") {
            if !output.is_empty() {
                self.expect(",")?;
            }
            let is_optional = self.optional();
            let (Kind::Name(name) | Kind::Quoted(name)) = self.kind().clone() else {
                return Err(self.unexpected());
            };
            self.step();
            let kind = match self.word("as") {
                true => self.full_type()?,
                false => TypeExpr::Named("any".into()),
            };
            output.push(FieldType {
                name,
                is_optional,
                kind,
            });
        }
        Ok(output)
    }

    /// Слово `optional` перед именем.
    fn optional(&mut self) -> bool {
        let found = matches!(self.kind(), Kind::Name(name) if &**name == "optional")
            && matches!(self.ahead(1), Kind::Name(_) | Kind::Quoted(_));
        if found {
            self.step();
        }
        found
    }

    fn field_types(&mut self) -> Result<(Vec<FieldType>, bool), Fault> {
        self.expect("[")?;
        let mut fields: Vec<FieldType> = Vec::new();
        let mut is_open = false;
        while !self.take("]") {
            if !fields.is_empty() {
                self.expect(",")?;
            }
            if self.take("...") {
                is_open = true;
                self.expect("]")?;
                break;
            }
            let is_optional = self.optional();
            let name = self.field_name()?;
            let kind = if self.take("=") {
                self.full_type()?
            } else {
                TypeExpr::Named("any".into())
            };
            fields.push(FieldType {
                name,
                is_optional,
                kind,
            });
        }
        Ok((fields, is_open))
    }
}
