//! Команды и окружения, которые задаёт сам документ.

use std::collections::HashMap;
use std::rc::Rc;

use crate::engine::Engine;
use crate::token::{Kind, Place, Token, plain, source, trim};

/// Больше аргументов у команды не бывает.
const MAX_ARGUMENTS: usize = 9;
/// Стоит на месте аргумента, которого нет: `\IfNoValueTF` узнаёт его.
const ABSENT: &str = "-NoValue-";

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Argument {
    Required,
    /// С тем, что стоит вместо пропущенного.
    Optional(Option<Rc<[Token]>>),
    Star,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Shape {
    List(Vec<Argument>),
    /// Знаки `\def`, между которыми стоят аргументы.
    Pattern(Vec<Token>),
}

/// Теорема, лемма, определение.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Theorem {
    pub title: Rc<[Token]>,
    /// Счётчик номера. `None` — номера нет.
    pub counter: Option<Rc<str>>,
    pub is_italic: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Definition {
    Macro {
        shape: Shape,
        body: Rc<[Token]>,
    },
    Environment {
        shape: Shape,
        begin: Rc<[Token]>,
        end: Rc<[Token]>,
    },
    Theorem(Theorem),
    /// Другое имя встроенной команды.
    Alias(Rc<str>),
    /// Другое имя знака.
    Sign(Token),
}

pub(crate) type Definitions = HashMap<Rc<str>, Rc<Definition>>;

impl Engine<'_> {
    pub(crate) fn define_command(&mut self, name: &str) -> bool {
        match name {
            "newcommand" | "renewcommand" | "providecommand" | "DeclareRobustCommand" => {
                self.star();
                let own = self.required();
                let shape = self.shape();
                let body = body(self.required());
                let Some(own) = target(&own) else {
                    return true;
                };
                // Готовая команда важнее запасной.
                if name != "providecommand" || !self.knows(&own) {
                    self.define(own, Definition::Macro { shape, body });
                }
            }
            "NewDocumentCommand"
            | "RenewDocumentCommand"
            | "ProvideDocumentCommand"
            | "DeclareDocumentCommand" => {
                let own = self.required();
                let shape = self.document_shape();
                let body = body(self.required());
                if let Some(own) = target(&own) {
                    self.define(own, Definition::Macro { shape, body });
                }
            }
            "newenvironment" | "renewenvironment" => {
                self.star();
                let own = self.name();
                let shape = self.shape();
                self.environment_of(own, shape);
            }
            "NewDocumentEnvironment" | "RenewDocumentEnvironment" => {
                let own = self.name();
                let shape = self.document_shape();
                self.environment_of(own, shape);
            }
            "def" | "gdef" | "edef" | "xdef" => self.primitive(matches!(name, "gdef" | "xdef")),
            "let" => self.alias(),
            "DeclareMathOperator" => {
                self.star();
                let own = self.required();
                let words = self.required();
                if let Some(own) = target(&own) {
                    let place = self.place;
                    let mut body = vec![
                        Token::command("operatorname", place),
                        Token::new(Kind::Open, place),
                    ];
                    body.extend(words);
                    body.push(Token::new(Kind::Close, place));
                    let shape = Shape::List(Vec::new());
                    let body = body.into();
                    self.define(own, Definition::Macro { shape, body });
                }
            }
            "DeclarePairedDelimiter" => {
                let own = self.required();
                let (open, close) = (self.required(), self.required());
                if let Some(own) = target(&own) {
                    let place = self.place;
                    let mut body = vec![Token::command("left", place)];
                    body.extend(open);
                    body.push(Token::new(Kind::Parameter(2), place));
                    body.push(Token::command("right", place));
                    body.extend(close);
                    let shape = Shape::List(vec![Argument::Star, Argument::Required]);
                    let body = body.into();
                    self.define(own, Definition::Macro { shape, body });
                }
            }
            "csname" => {
                let name = self.until(|token| token.is_command("endcsname"));
                let name = self.flat(&name);
                let token = Token::command(&name, self.place);
                self.mouth.back(token);
            }
            "expandafter" => {
                let first = self.next();
                if let Some(second) = self.next()
                    && !self.expand(&second)
                {
                    self.mouth.back(second);
                }
                if let Some(first) = first {
                    self.mouth.back(first);
                }
            }
            "IfNoValueTF" | "IfValueTF" => {
                let is_absent = source(&self.required()) == ABSENT;
                self.choose(is_absent == (name == "IfNoValueTF"));
            }
            "IfBooleanTF" => {
                let is_set = source(&self.required()) == "1";
                self.choose(is_set);
            }
            _ => return false,
        }
        true
    }

    /// Оставляет один аргумент из двух.
    pub(crate) fn choose(&mut self, is_first: bool) {
        let (first, second) = (self.required(), self.required());
        self.mouth.push(if is_first { first } else { second });
    }

    fn environment_of(&mut self, name: String, shape: Shape) {
        let (begin, end) = (body(self.required()), body(self.required()));
        let own = Rc::new(Definition::Environment { shape, begin, end });
        self.define_environment(name.into(), own);
    }

    /// Число аргументов и значение первого, если его пропустят.
    fn shape(&mut self) -> Shape {
        let count = self.optional().map(|own| source(&own));
        let count = count.and_then(|own| own.trim().parse::<usize>().ok());
        let mut list = vec![Argument::Required; count.unwrap_or(0).min(MAX_ARGUMENTS)];
        if let Some(default) = self.optional()
            && let Some(first) = list.first_mut()
        {
            *first = Argument::Optional(Some(default.into()));
        }
        Shape::List(list)
    }

    /// Аргументы в записи `m o O{…} s`.
    fn document_shape(&mut self) -> Shape {
        let tokens = self.required();
        let mut list = Vec::new();
        let mut index = 0;
        while let Some(token) = tokens.get(index) {
            index += 1;
            match token.kind {
                Kind::Char('m') => list.push(Argument::Required),
                Kind::Char('o') => list.push(Argument::Optional(None)),
                Kind::Char('s') => list.push(Argument::Star),
                Kind::Char('O') => {
                    let mut depth = 0_i32;
                    let start = index;
                    for token in &tokens[start..] {
                        index += 1;
                        match token.kind {
                            Kind::Open => depth += 1,
                            Kind::Close => depth -= 1,
                            _ => {}
                        }
                        if depth <= 0 {
                            break;
                        }
                    }
                    let default = crate::args::unwrapped(trim(&tokens[start..index])).into();
                    list.push(Argument::Optional(Some(default)));
                }
                _ => {}
            }
        }
        list.truncate(MAX_ARGUMENTS);
        Shape::List(list)
    }

    fn primitive(&mut self, is_global: bool) {
        let Some(name) = self.next().as_ref().and_then(Token::name).cloned() else {
            return;
        };
        let pattern = self.until_open();
        let body = body(self.group());
        let pattern = parameters(pattern);
        let shape = match pattern.is_empty() {
            true => Shape::List(Vec::new()),
            false => Shape::Pattern(pattern),
        };
        let own = Definition::Macro { shape, body };
        match is_global {
            true => {
                self.macros.insert(name, Rc::new(own));
            }
            false => self.define(name, own),
        }
    }

    /// Знаки до открывающей скобки вместе с ней.
    fn until_open(&mut self) -> Vec<Token> {
        let mut output = Vec::new();
        while let Some(token) = self.next() {
            match token.kind {
                Kind::Open => break,
                Kind::Stop => {
                    self.mouth.back(token);
                    break;
                }
                _ => output.push(token),
            }
        }
        output
    }

    fn alias(&mut self) {
        let name = self.next().as_ref().and_then(Token::name).cloned();
        let mut other = self.next();
        while other.as_ref().is_some_and(|own| own.kind == Kind::Space) {
            other = self.next();
        }
        if other
            .as_ref()
            .is_some_and(|own| own.kind == Kind::Char('='))
        {
            other = self.next();
        }
        let (Some(name), Some(other)) = (name, other) else {
            return;
        };
        let own = match other.name() {
            Some(known) => match self.macros.get(known) {
                Some(own) => (**own).clone(),
                None => Definition::Alias(known.clone()),
            },
            None => Definition::Sign(other),
        };
        self.define(name, own);
    }

    /// Раскрывает команду документа. `false` — это не такая команда.
    pub(crate) fn expand(&mut self, token: &Token) -> bool {
        let own = token.name().and_then(|name| self.macros.get(name)).cloned();
        match own.as_deref() {
            Some(Definition::Macro { shape, body }) => {
                let arguments = self.arguments(shape);
                self.mouth.push(filled(body, &arguments, token.place));
            }
            Some(Definition::Alias(name)) => {
                self.mouth.back(Token::command(name, token.place));
            }
            Some(Definition::Sign(sign)) => {
                self.mouth.back(Token::new(sign.kind.clone(), token.place))
            }
            _ => return false,
        }
        true
    }

    pub(crate) fn arguments(&mut self, shape: &Shape) -> Vec<Vec<Token>> {
        match shape {
            Shape::List(list) => {
                let mut output = Vec::with_capacity(list.len());
                for argument in list {
                    let own = match argument {
                        Argument::Required => self.required(),
                        Argument::Optional(default) => match (self.optional(), default) {
                            (Some(own), _) => own,
                            (None, Some(default)) => default.to_vec(),
                            (None, None) => plain(ABSENT, self.place),
                        },
                        Argument::Star => {
                            let sign = if self.star() { "1" } else { "0" };
                            plain(sign, self.place)
                        }
                    };
                    output.push(own);
                }
                output
            }
            Shape::Pattern(pattern) => self.matched(pattern),
        }
    }

    fn matched(&mut self, pattern: &[Token]) -> Vec<Vec<Token>> {
        let mut output = Vec::new();
        let mut parts = pattern.iter().peekable();
        while let Some(part) = parts.next() {
            if !matches!(part.kind, Kind::Parameter(_)) {
                // Знак-разделитель перед первым аргументом.
                if let Some(token) = self.next()
                    && token.kind != part.kind
                {
                    self.mouth.back(token);
                }
                continue;
            }
            let mark = parts.peek().map(|next| next.kind.clone());
            output.push(match mark {
                Some(mark) if !matches!(mark, Kind::Parameter(_)) => {
                    parts.next();
                    let own = self.until(|token| token.kind == mark);
                    crate::args::unwrapped(&own).to_vec()
                }
                _ => self.required(),
            });
        }
        output
    }

    /// Есть ли такая команда: своя или встроенная.
    pub(crate) fn knows(&self, name: &str) -> bool {
        self.macros.contains_key(name) || crate::engine::is_built_in(name)
    }
}

/// Имя определяемой команды.
fn target(tokens: &[Token]) -> Option<Rc<str>> {
    trim(tokens).first().and_then(Token::name).cloned()
}

fn body(tokens: Vec<Token>) -> Rc<[Token]> {
    parameters(tokens).into()
}

/// Собирает `#1` в один знак, а `##` в один `#`: он нужен вложенным
/// определениям.
fn parameters(tokens: Vec<Token>) -> Vec<Token> {
    let mut output = Vec::with_capacity(tokens.len());
    let mut tokens = tokens.into_iter().peekable();
    while let Some(token) = tokens.next() {
        if token.kind != Kind::Hash {
            output.push(token);
            continue;
        }
        match tokens.peek().map(|next| next.kind.clone()) {
            Some(Kind::Char(digit @ '1'..='9')) => {
                tokens.next();
                let number = digit as u8 - b'0';
                output.push(Token::new(Kind::Parameter(number), token.place));
            }
            Some(Kind::Hash) => {
                tokens.next();
                output.push(token);
            }
            _ => output.push(token),
        }
    }
    output
}

/// Тело с подставленными аргументами. Его знаки стоят там, где вызвана команда.
pub(crate) fn filled(body: &[Token], arguments: &[Vec<Token>], place: Place) -> Vec<Token> {
    let mut output = Vec::with_capacity(body.len());
    for token in body {
        match token.kind {
            Kind::Parameter(number) => {
                let own = arguments.get(usize::from(number) - 1);
                output.extend(own.into_iter().flatten().cloned());
            }
            _ => output.push(Token::new(token.kind.clone(), place)),
        }
    }
    output
}
