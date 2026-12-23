//! Разбор строчной записи.

use crate::model::SEPARATOR;
use crate::print::MATRICES;
use crate::symbols::{accent, character, is_function, is_operator, operator, usual_placement};
use crate::{EquationError, Node, Placement, Row, Style};

const MAX_LENGTH: usize = 20_000;
/// Сколько разборов может быть вложено друг в друга. Одна группа занимает два.
const MAX_DEPTH: usize = 100;

type Parsed<T> = Result<T, EquationError>;

pub(crate) fn parse(text: &str) -> Parsed<Row> {
    let text = without_marks(text.trim());
    if text.len() > MAX_LENGTH {
        return Err(EquationError::TooLong);
    }
    let mut parser = Parser {
        tokens: tokens(text),
        next: 0,
        depth: 0,
    };
    parser.row(Style::Italic, Until::End)
}

/// Снимает знаки, которыми уравнение выделяют в тексте LaTeX.
fn without_marks(text: &str) -> &str {
    for (open, close) in [("$$", "$$"), ("$", "$"), ("\\[", "\\]"), ("\\(", "\\)")] {
        let inner = text
            .strip_prefix(open)
            .and_then(|text| text.strip_suffix(close));
        if let Some(inner) = inner {
            return inner.trim();
        }
    }
    text
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Token<'a> {
    Blank,
    Char(char),
    /// Знак после обратной черты: `\{`, `\%`, `\,`.
    Escaped(char),
    Command(&'a str),
    Open,
    Close,
    Sub,
    Sup,
    Cell,
    Break,
}

impl Token<'_> {
    fn describe(self) -> String {
        match self {
            Token::Blank => " ".into(),
            Token::Char(symbol) => symbol.to_string(),
            Token::Escaped(symbol) => format!("\\{symbol}"),
            Token::Command(name) => format!("\\{name}"),
            Token::Open => "{".into(),
            Token::Close => "}".into(),
            Token::Sub => "_".into(),
            Token::Sup => "^".into(),
            Token::Cell => "&".into(),
            Token::Break => "\\\\".into(),
        }
    }
}

/// Знаки вместе с их порядковыми номерами.
fn tokens(text: &str) -> Vec<(usize, Token<'_>)> {
    let mut output = Vec::new();
    let mut symbols = text.char_indices().enumerate().peekable();
    while let Some((at, (start, symbol))) = symbols.next() {
        let token = match symbol {
            '{' => Token::Open,
            '}' => Token::Close,
            '_' => Token::Sub,
            '^' => Token::Sup,
            '&' => Token::Cell,
            '~' => Token::Char('\u{A0}'),
            ' ' | '\t' | '\n' | '\r' => Token::Blank,
            '\\' => {
                let mut end = start + 1;
                while let Some((_, (from, letter))) =
                    symbols.next_if(|(_, (_, next))| next.is_ascii_alphabetic())
                {
                    end = from + letter.len_utf8();
                }
                match &text[start + 1..end] {
                    "" => match symbols.next() {
                        Some((_, (_, '\\'))) => Token::Break,
                        Some((_, (_, other))) => Token::Escaped(other),
                        None => Token::Command(""),
                    },
                    name => Token::Command(name),
                }
            }
            symbol => Token::Char(symbol),
        };
        output.push((at + 1, token));
    }
    output
}

/// Где заканчивается читаемая последовательность.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Until {
    End,
    /// `}`
    Group,
    /// `]` показателя корня.
    Degree,
    /// `)` аргумента функции.
    Argument,
    /// `\middle` или `\right`.
    Fence,
    /// `&`, `\\` или `\end` в матрице.
    Cell,
    /// `\\` или `\end` в системе уравнений.
    Line,
}

impl Until {
    fn stops_at(self, token: Token) -> bool {
        match self {
            Self::End => false,
            Self::Group => token == Token::Close,
            Self::Degree => token == Token::Char(']'),
            Self::Argument => token == Token::Char(')'),
            Self::Fence => matches!(token, Token::Command("middle" | "right")),
            Self::Cell => matches!(token, Token::Cell | Token::Break | Token::Command("end")),
            Self::Line => matches!(token, Token::Break | Token::Command("end")),
        }
    }

    fn wanted(self) -> &'static str {
        match self {
            Self::End | Self::Group => "}",
            Self::Degree => "]",
            Self::Argument => ")",
            Self::Fence => "\\right",
            Self::Cell | Self::Line => "\\end",
        }
    }
}

struct Parser<'a> {
    tokens: Vec<(usize, Token<'a>)>,
    next: usize,
    depth: usize,
}

impl<'a> Parser<'a> {
    /// Следующий значащий знак. Пробелы в формуле ничего не означают.
    fn peek(&mut self) -> Option<Token<'a>> {
        while let Some((_, Token::Blank)) = self.tokens.get(self.next) {
            self.next += 1;
        }
        self.tokens.get(self.next).map(|(_, token)| *token)
    }

    fn take(&mut self) -> Option<Token<'a>> {
        let token = self.peek()?;
        self.next += 1;
        Some(token)
    }

    /// Номер последнего прочитанного знака.
    fn at(&self) -> usize {
        let last = self.next.saturating_sub(1);
        self.tokens.get(last).map_or(0, |(at, _)| *at)
    }

    fn skip_if(&mut self, token: Token) -> bool {
        let found = self.peek() == Some(token);
        self.next += usize::from(found);
        found
    }

    fn expect(&mut self, token: Token, wanted: &'static str) -> Parsed<()> {
        match self.take() {
            Some(found) if found == token => Ok(()),
            Some(found) => Err(self.unexpected(found)),
            None => Err(EquationError::Unclosed { wanted }),
        }
    }

    fn unexpected(&self, token: Token) -> EquationError {
        EquationError::Unexpected {
            at: self.at(),
            found: token.describe(),
        }
    }

    fn descend(&mut self) -> Parsed<()> {
        self.depth += 1;
        match self.depth > MAX_DEPTH {
            true => Err(EquationError::TooDeep),
            false => Ok(()),
        }
    }

    /// Читает до знака, который завершает последовательность, не забирая его.
    fn row(&mut self, style: Style, until: Until) -> Parsed<Row> {
        self.descend()?;
        let mut row = Row::default();
        loop {
            match self.peek() {
                None if until == Until::End => break,
                None => {
                    return Err(EquationError::Unclosed {
                        wanted: until.wanted(),
                    });
                }
                Some(token) if until.stops_at(token) => break,
                Some(Token::Cell) if until == Until::Line => {
                    self.next += 1;
                    row.extend(Row::text("&", style));
                }
                Some(Token::Char('(')) if until == Until::Argument => {
                    row.extend(self.parenthesis(style)?);
                }
                Some(_) => row.extend(self.scripted(style)?),
            }
        }
        self.depth -= 1;
        Ok(row)
    }

    fn group(&mut self, style: Style) -> Parsed<Row> {
        self.expect(Token::Open, "{")?;
        let row = self.row(style, Until::Group)?;
        self.expect(Token::Close, "}")?;
        Ok(row)
    }

    /// Обычные скобки вместе с содержимым.
    fn parenthesis(&mut self, style: Style) -> Parsed<Row> {
        self.expect(Token::Char('('), "(")?;
        let mut row = Row::text("(", style);
        row.extend(self.row(style, Until::Argument)?);
        // Индекс после скобки относится к ней самой.
        row.extend(self.scripted(style)?);
        Ok(row)
    }

    /// Один знак или группа вместе с индексами.
    fn scripted(&mut self, style: Style) -> Parsed<Row> {
        let base = match self.peek() {
            Some(Token::Sub | Token::Sup) => Row::default(),
            _ => self.atom(style)?,
        };
        let (sub, sup) = self.scripts(style)?;
        Ok(match (&sub, &sup) {
            (None, None) => base,
            _ => Node::Script { base, sub, sup }.into(),
        })
    }

    fn scripts(&mut self, style: Style) -> Parsed<(Option<Row>, Option<Row>)> {
        let (mut sub, mut sup) = (None, None);
        loop {
            let place = match self.peek() {
                Some(Token::Sub) => &mut sub,
                Some(Token::Sup) => &mut sup,
                _ => return Ok((sub, sup)),
            };
            self.next += 1;
            if place.is_some() {
                return Err(EquationError::RepeatedScript { at: self.at() });
            }
            *place = Some(self.required(style)?);
        }
    }

    /// Обязательная часть команды: группа или один знак.
    fn required(&mut self, style: Style) -> Parsed<Row> {
        match self.peek() {
            None => Err(EquationError::Unclosed { wanted: "{…}" }),
            Some(_) => self.atom(style),
        }
    }

    /// Выражение после имени функции или знака суммы.
    fn argument(&mut self, style: Style) -> Parsed<Row> {
        match self.peek() {
            Some(Token::Char('(')) => self.parenthesis(style),
            Some(Token::Open | Token::Char(_) | Token::Escaped(_) | Token::Sub | Token::Sup) => {
                self.scripted(style)
            }
            Some(Token::Command(name)) if !matches!(name, "right" | "middle" | "end") => {
                self.scripted(style)
            }
            _ => Ok(Row::default()),
        }
    }

    fn atom(&mut self, style: Style) -> Parsed<Row> {
        self.descend()?;
        let row = self.single(style)?;
        self.depth -= 1;
        Ok(row)
    }

    fn single(&mut self, style: Style) -> Parsed<Row> {
        match self.peek() {
            Some(Token::Open) => return self.group(style),
            None => return Err(EquationError::Unclosed { wanted: "{…}" }),
            _ => {}
        }
        let Some(token) = self.take() else {
            return Ok(Row::default());
        };
        match token {
            Token::Char(symbol) if is_operator(symbol) => self.operator(symbol, style),
            Token::Char('$') => Err(self.unexpected(token)),
            Token::Char(symbol) if symbol.is_control() => Err(self.unexpected(token)),
            Token::Char(symbol) => Ok(Row::text(symbol, style)),
            Token::Escaped(symbol) => match escaped(symbol) {
                Some(text) => Ok(Row::text(text, style)),
                None => Err(self.unexpected(token)),
            },
            Token::Command(name) => self.command(name, style),
            _ => Err(self.unexpected(token)),
        }
    }

    fn command(&mut self, name: &str, style: Style) -> Parsed<Row> {
        let at = self.at();
        if let Some(symbol) = character(name) {
            return Ok(Row::text(symbol, style));
        }
        if let Some(symbol) = operator(name) {
            return self.operator(symbol, style);
        }
        if let Some(mark) = accent(name) {
            let body = self.required(style)?;
            return Ok(Node::Accent { mark, body }.into());
        }
        if is_function(name) {
            return self.function(name.to_owned(), style);
        }
        let node = match name {
            "frac" | "dfrac" | "tfrac" => Node::Fraction {
                top: self.required(style)?,
                bottom: self.required(style)?,
            },
            "sqrt" => {
                let degree = match self.skip_if(Token::Char('[')) {
                    true => {
                        let row = self.row(style, Until::Degree)?;
                        self.expect(Token::Char(']'), "]")?;
                        Some(row)
                    }
                    false => None,
                };
                Node::Root {
                    degree,
                    body: self.required(style)?,
                }
            }
            "overline" | "underline" => Node::Bar {
                is_over: name == "overline",
                body: self.required(style)?,
            },
            "left" => self.fence(style)?,
            "begin" => self.environment(style)?,
            "operatorname" => {
                let name = self.name()?;
                return self.function(name, style);
            }
            "mathit" => return self.group(Style::Italic),
            "mathrm" => return self.group(Style::Plain),
            "mathbf" => return self.group(Style::Bold),
            "boldsymbol" | "bm" => return self.group(Style::BoldItalic),
            "text" | "textrm" | "mbox" => return self.words(),
            _ => {
                let name = name.to_owned();
                return Err(EquationError::UnknownCommand { at, name });
            }
        };
        Ok(node.into())
    }

    fn operator(&mut self, symbol: char, style: Style) -> Parsed<Row> {
        let mut placement = usual_placement(symbol);
        while let Some(Token::Command(name @ ("limits" | "nolimits"))) = self.peek() {
            self.next += 1;
            placement = match name {
                "limits" => Placement::UnderOver,
                _ => Placement::Side,
            };
        }
        let (sub, sup) = self.scripts(style)?;
        let body = self.argument(style)?;
        Ok(Node::Operator {
            symbol,
            placement,
            sub,
            sup,
            body,
        }
        .into())
    }

    fn function(&mut self, name: String, style: Style) -> Parsed<Row> {
        // Где стоит индекс, решает само имя.
        while let Some(Token::Command("limits" | "nolimits")) = self.peek() {
            self.next += 1;
        }
        let (low, high) = self.scripts(style)?;
        let body = self.argument(style)?;
        Ok(Node::Function {
            name,
            low,
            high,
            body,
        }
        .into())
    }

    /// Имя в фигурных скобках из одних букв.
    fn name(&mut self) -> Parsed<String> {
        self.expect(Token::Open, "{")?;
        let mut name = String::new();
        loop {
            match self.take() {
                Some(Token::Close) if !name.is_empty() => return Ok(name),
                Some(Token::Char(symbol)) if symbol.is_alphabetic() || symbol == '*' => {
                    name.push(symbol);
                }
                Some(token) => return Err(self.unexpected(token)),
                None => return Err(EquationError::Unclosed { wanted: "}" }),
            }
        }
    }

    /// Слова с пробелами. Остальные команды внутри них не действуют.
    fn words(&mut self) -> Parsed<Row> {
        self.expect(Token::Open, "{")?;
        let mut text = String::new();
        loop {
            let Some((_, token)) = self.tokens.get(self.next).copied() else {
                return Err(EquationError::Unclosed { wanted: "}" });
            };
            self.next += 1;
            match token {
                Token::Close => return Ok(Row::text(text, Style::Words)),
                Token::Blank => text.push(' '),
                Token::Char(symbol) if !symbol.is_control() => text.push(symbol),
                Token::Escaped(symbol) => match escaped(symbol) {
                    Some(symbol) => text.push(symbol),
                    None => return Err(self.unexpected(token)),
                },
                Token::Command(name) => match character(name) {
                    Some(symbol) => {
                        text.push(symbol);
                        let rest = self.tokens[self.next..].iter().map(|(_, token)| *token);
                        if rest.take(2).eq([Token::Open, Token::Close]) {
                            self.next += 2;
                        }
                    }
                    None => return Err(self.unexpected(token)),
                },
                _ => return Err(self.unexpected(token)),
            }
        }
    }

    fn fence(&mut self, style: Style) -> Parsed<Node> {
        let open = self.delimiter()?;
        let mut separator = None;
        let mut parts = Vec::new();
        loop {
            parts.push(self.row(style, Until::Fence)?);
            if self.take() == Some(Token::Command("right")) {
                break;
            }
            let found = self.delimiter()?;
            let at = self.at();
            match (found, separator) {
                (None, _) => return Err(self.unexpected(Token::Char('.'))),
                (Some(found), Some(known)) if found != known => {
                    return Err(EquationError::MixedSeparators { at });
                }
                _ => separator = found,
            }
        }
        Ok(Node::Fence {
            open,
            separator: separator.unwrap_or(SEPARATOR),
            close: self.delimiter()?,
            parts,
        })
    }

    /// Скобка после `\left`, `\middle` и `\right`. Точка означает, что её нет.
    fn delimiter(&mut self) -> Parsed<Option<char>> {
        const KNOWN: &str = "()[]{}|‖⟨⟩⌊⌋⌈⌉/";
        let Some(token) = self.take() else {
            return Err(EquationError::Unclosed { wanted: ")" });
        };
        let symbol = match token {
            Token::Char('.') => return Ok(None),
            Token::Char('<') => Some('⟨'),
            Token::Char('>') => Some('⟩'),
            Token::Char(symbol) => Some(symbol),
            Token::Escaped('|') => Some('‖'),
            Token::Escaped(symbol @ ('{' | '}')) => Some(symbol),
            Token::Command(name) => character(name),
            _ => None,
        };
        match symbol.filter(|symbol| KNOWN.contains(*symbol)) {
            Some(symbol) => Ok(Some(symbol)),
            None => Err(self.unexpected(token)),
        }
    }

    fn environment(&mut self, style: Style) -> Parsed<Node> {
        let at = self.at();
        let name = self.name()?;
        let fence = |open, close, node: Node| Node::Fence {
            open,
            separator: SEPARATOR,
            close,
            parts: vec![node.into()],
        };
        let pair = MATRICES.iter().find(|(known, _)| *known == name);
        let node = match (name.as_str(), pair) {
            ("matrix", _) => Node::Matrix(self.cells(style)?),
            (_, Some((_, (open, close)))) => {
                let matrix = Node::Matrix(self.cells(style)?);
                fence(Some(*open), Some(*close), matrix)
            }
            ("cases", _) => fence(Some('{'), None, Node::Lines(self.lines(style)?)),
            ("aligned" | "align" | "align*" | "gathered", _) => Node::Lines(self.lines(style)?),
            _ => return Err(EquationError::UnknownEnvironment { at, name }),
        };
        let closing = self.name()?;
        match closing == name {
            true => Ok(node),
            false => Err(EquationError::Unexpected {
                at: self.at(),
                found: format!("\\end{{{closing}}}"),
            }),
        }
    }

    fn cells(&mut self, style: Style) -> Parsed<Vec<Vec<Row>>> {
        let mut rows = vec![Vec::new()];
        loop {
            let cell = self.row(style, Until::Cell)?;
            if let Some(row) = rows.last_mut() {
                row.push(cell);
            }
            match self.take() {
                Some(Token::Cell) => {}
                Some(Token::Break) => rows.push(Vec::new()),
                _ => break,
            }
        }
        // Перенос после последней строки новой строки не начинает.
        let is_blank = |row: &Vec<Row>| matches!(row.as_slice(), [cell] if cell.is_empty());
        if rows.len() > 1 && rows.last().is_some_and(is_blank) {
            rows.pop();
        }
        let width = rows.iter().map(Vec::len).max().unwrap_or(0);
        for row in &mut rows {
            row.resize(width, Row::default());
        }
        Ok(rows)
    }

    fn lines(&mut self, style: Style) -> Parsed<Vec<Row>> {
        let mut rows = Vec::new();
        loop {
            rows.push(self.row(style, Until::Line)?);
            if self.take() != Some(Token::Break) {
                break;
            }
        }
        if rows.len() > 1 && rows.last().is_some_and(Row::is_empty) {
            rows.pop();
        }
        Ok(rows)
    }
}

fn escaped(symbol: char) -> Option<char> {
    match symbol {
        '{' | '}' | '_' | '&' | '%' | '#' | '$' | ' ' => Some(symbol),
        '|' => Some('‖'),
        ',' => Some('\u{2009}'),
        ':' | '>' => Some('\u{205F}'),
        ';' => Some('\u{2004}'),
        _ => None,
    }
}
