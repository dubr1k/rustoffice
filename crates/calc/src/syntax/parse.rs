use ro_i18n::{Language, Localize, Phrase, localized_error, tr};

use super::ast::{
    ArrayLiteral, Axis, BinaryOp, Corner, Expr, RangeRef, SheetSpec, StructuredItem, StructuredRef,
    UnaryOp,
};
use super::field;
use super::function_value::{self, Parameters};
use super::locale::{FormulaLocale, RefStyle, strip_file_prefix};
use crate::address::{Cell, MAX_COLUMNS, MAX_ROWS, parse_column};
use crate::value::Value;
use crate::{ErrorKind, catalog};

/// Предел длины формулы в Excel.
const MAX_LENGTH: usize = 8192;
/// Excel допускает 64 уровня вложенных функций, скобок может быть больше.
const MAX_DEPTH: usize = 160;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    /// Позиция в байтах от начала выражения.
    pub at: usize,
    pub message: Phrase,
    /// Символ, к которому относится сообщение.
    pub symbol: Option<char>,
}

impl Localize for ParseError {
    fn localize(&self, language: Language) -> String {
        let message = self.message.get(language);
        let place = self.at + 1;
        match self.symbol {
            Some(symbol) => tr!(
                language,
                "{message} «{symbol}» (позиция {place})",
                "{message} \"{symbol}\" (position {place})"
            ),
            None => tr!(
                language,
                "{message} (позиция {place})",
                "{message} (position {place})"
            ),
        }
    }
}

localized_error!(ParseError);

type Parsed = Result<Expr, ParseError>;

/// Разбирает выражение. Начальный знак `=` необязателен.
pub fn parse(text: &str, locale: Language, style: RefStyle, origin: Cell) -> Parsed {
    let body = text.strip_prefix('=').unwrap_or(text);
    let mut parser = Parser {
        text: body,
        at: 0,
        depth: 0,
        locale,
        style,
        origin,
        parameters: Parameters::default(),
    };
    if body.chars().count() > MAX_LENGTH {
        return Err(parser.error(
            "формула длиннее 8192 символов",
            "the formula is longer than 8192 characters",
        ));
    }
    let expr = parser.comparison()?;
    parser.skip_space();
    if parser.at < body.len() {
        return Err(parser.error(
            "лишние символы в конце выражения",
            "unexpected characters after the expression",
        ));
    }
    Ok(expr)
}

struct Parser<'a> {
    text: &'a str,
    at: usize,
    depth: usize,
    locale: Language,
    style: RefStyle,
    /// Ячейка с формулой. Нужна для относительных адресов R1C1.
    origin: Cell,
    parameters: Parameters,
}

impl<'a> Parser<'a> {
    fn error(&self, russian: &'static str, english: &'static str) -> ParseError {
        ParseError {
            at: self.at,
            message: Phrase::new(russian, english),
            symbol: None,
        }
    }

    fn error_at(&self, symbol: char, russian: &'static str, english: &'static str) -> ParseError {
        ParseError {
            symbol: Some(symbol),
            ..self.error(russian, english)
        }
    }

    fn rest(&self) -> &'a str {
        &self.text[self.at..]
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn skip_space(&mut self) {
        let rest = self.rest();
        self.at += rest.len() - rest.trim_start().len();
    }

    /// Пропускает пробелы и забирает символ, если он совпал.
    fn eat(&mut self, symbol: char) -> bool {
        self.skip_space();
        if self.peek() == Some(symbol) {
            self.at += symbol.len_utf8();
            true
        } else {
            false
        }
    }

    fn expect(&mut self, symbol: char) -> Result<(), ParseError> {
        if self.eat(symbol) {
            Ok(())
        } else {
            Err(self.error_at(symbol, "ожидался символ", "expected"))
        }
    }

    fn comparison(&mut self) -> Parsed {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(self.error(
                "слишком глубокая вложенность",
                "the expression is nested too deeply",
            ));
        }
        let mut left = self.concat()?;
        loop {
            self.skip_space();
            let rest = self.rest();
            let (op, length) = if rest.starts_with("<>") {
                (BinaryOp::NotEqual, 2)
            } else if rest.starts_with("<=") {
                (BinaryOp::LessEqual, 2)
            } else if rest.starts_with(">=") {
                (BinaryOp::GreaterEqual, 2)
            } else if rest.starts_with('<') {
                (BinaryOp::Less, 1)
            } else if rest.starts_with('>') {
                (BinaryOp::Greater, 1)
            } else if rest.starts_with('=') {
                (BinaryOp::Equal, 1)
            } else {
                break;
            };
            self.at += length;
            let right = self.concat()?;
            left = Expr::Binary(op, Box::new(left), Box::new(right));
        }
        self.depth -= 1;
        Ok(left)
    }

    fn concat(&mut self) -> Parsed {
        let mut left = self.additive()?;
        while self.eat('&') {
            let right = self.additive()?;
            left = Expr::Binary(BinaryOp::Concat, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn additive(&mut self) -> Parsed {
        let mut left = self.multiplicative()?;
        loop {
            let op = if self.eat('+') {
                BinaryOp::Add
            } else if self.eat('-') {
                BinaryOp::Subtract
            } else {
                return Ok(left);
            };
            let right = self.multiplicative()?;
            left = Expr::Binary(op, Box::new(left), Box::new(right));
        }
    }

    fn multiplicative(&mut self) -> Parsed {
        let mut left = self.power()?;
        loop {
            let op = if self.eat('*') {
                BinaryOp::Multiply
            } else if self.eat('/') {
                BinaryOp::Divide
            } else {
                return Ok(left);
            };
            let right = self.power()?;
            left = Expr::Binary(op, Box::new(left), Box::new(right));
        }
    }

    /// Степень левоассоциативна, а унарный минус сильнее степени: `-2^2` равно 4.
    fn power(&mut self) -> Parsed {
        let mut left = self.unary()?;
        while self.eat('^') {
            let right = self.unary()?;
            left = Expr::Binary(BinaryOp::Power, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn unary(&mut self) -> Parsed {
        let op = if self.eat('-') {
            UnaryOp::Minus
        } else if self.eat('+') {
            UnaryOp::Plus
        } else {
            let mut expr = self.reference_level()?;
            while self.eat('%') {
                expr = Expr::Percent(Box::new(expr));
            }
            return Ok(expr);
        };
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(self.error(
                "слишком глубокая вложенность",
                "the expression is nested too deeply",
            ));
        }
        let inner = self.unary()?;
        self.depth -= 1;
        Ok(Expr::Unary(op, Box::new(inner)))
    }

    /// Пересечение пробелом и двоеточие между вычисляемыми ссылками.
    fn reference_level(&mut self) -> Parsed {
        let mut left = self.ranged()?;
        while may_be_reference(&left) {
            let before = self.at;
            self.skip_space();
            if self.at == before || !self.starts_reference() {
                self.at = before;
                break;
            }
            let right = self.ranged()?;
            left = Expr::Binary(BinaryOp::Intersection, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn starts_reference(&self) -> bool {
        self.peek()
            .is_some_and(|c| c.is_alphabetic() || matches!(c, '$' | '\'' | '_' | '(' | '['))
    }

    fn ranged(&mut self) -> Parsed {
        let mut left = self.postfix()?;
        while may_be_reference(&left) {
            let before = self.at;
            if !self.eat(':') {
                self.at = before;
                break;
            }
            let right = self.postfix()?;
            left = Expr::Binary(BinaryOp::Range, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn postfix(&mut self) -> Parsed {
        let mut expr = self.primary()?;
        loop {
            if self.peek() == Some('#') && may_be_reference(&expr) {
                self.at += 1;
                expr = Expr::Spill(Box::new(expr));
            } else if self.peek() == Some('(')
                && matches!(expr, Expr::Call(..) | Expr::Invoke(..) | Expr::Paren(_))
            {
                self.at += 1;
                let arguments = self.arguments(None)?;
                expr = Expr::Invoke(Box::new(expr), arguments);
            } else if self.starts_field() && may_have_fields(&expr) {
                self.at += 1;
                let name = self.field_name()?;
                expr = field::field(expr, &name);
            } else {
                return Ok(expr);
            }
        }
    }

    /// Точка, за которой стоит имя поля.
    fn starts_field(&self) -> bool {
        let name = self.rest().strip_prefix('.');
        name.is_some_and(|rest| {
            rest.starts_with(|c: char| c.is_alphabetic() || matches!(c, '_' | '['))
        })
    }

    fn field_name(&mut self) -> Result<String, ParseError> {
        let name = match self.eat('[') {
            true => self.bracket_content()?,
            false => self
                .take_while(|c| c.is_alphanumeric() || c == '_')
                .to_owned(),
        };
        if name.is_empty() {
            return Err(self.error("пустое имя поля", "empty field name"));
        }
        if self.peek() == Some('(') {
            return Err(self.error(
                "функции после точки, например .SetFields(), не поддерживаются",
                "functions after a dot, such as .SetFields(), are not supported",
            ));
        }
        Ok(name)
    }

    fn primary(&mut self) -> Parsed {
        self.skip_space();
        let Some(symbol) = self.peek() else {
            return Err(self.error("выражение оборвано", "the expression is incomplete"));
        };
        match symbol {
            '(' => self.parenthesized(),
            '"' => self.string(),
            '{' => self.array(),
            '#' => self.error_literal(),
            '@' => {
                self.at += 1;
                let inner = self.postfix()?;
                Ok(Expr::Implicit(Box::new(inner)))
            }
            '[' if !self.has_sheet_prefix() => self.structured(None),
            _ => {
                if let Some(expr) = self.reference()? {
                    return Ok(expr);
                }
                if symbol.is_ascii_digit() || symbol == self.locale.decimal() {
                    return self.number();
                }
                self.name_or_call(None)
            }
        }
    }

    fn parenthesized(&mut self) -> Parsed {
        self.at += 1;
        let mut expr = self.comparison()?;
        while self.eat(self.locale.list()) {
            let right = self.comparison()?;
            expr = Expr::Binary(BinaryOp::Union, Box::new(expr), Box::new(right));
        }
        self.expect(')')?;
        Ok(Expr::Paren(Box::new(expr)))
    }

    fn string(&mut self) -> Parsed {
        let mut output = String::new();
        self.at += 1;
        loop {
            let rest = self.rest();
            let Some(end) = rest.find('"') else {
                return Err(self.error("не закрыта кавычка", "missing closing quote"));
            };
            output.push_str(&rest[..end]);
            self.at += end + 1;
            if self.peek() != Some('"') {
                return Ok(Expr::Text(output));
            }
            output.push('"');
            self.at += 1;
        }
    }

    fn number(&mut self) -> Parsed {
        let decimal = self.locale.decimal();
        let bytes = self.rest().as_bytes();
        let digits = |mut at: usize| {
            while bytes.get(at).is_some_and(u8::is_ascii_digit) {
                at += 1;
            }
            at
        };
        let mut end = digits(0);
        if bytes.get(end) == Some(&(decimal as u8)) {
            end = digits(end + 1);
        }
        if matches!(bytes.get(end), Some(b'e' | b'E')) {
            let sign = usize::from(matches!(bytes.get(end + 1), Some(b'+' | b'-')));
            let exponent = digits(end + 1 + sign);
            if exponent > end + 1 + sign {
                end = exponent;
            }
        }
        let source = self.rest()[..end].replace(decimal, ".");
        let source = literal_digits(source);
        let number: f64 = source
            .parse()
            .map_err(|_| self.error("неверная запись числа", "malformed number"))?;
        if !number.is_finite() {
            return Err(self.error(
                "число вне допустимых пределов",
                "the number is out of range",
            ));
        }
        self.at += end;
        Ok(Expr::Number(number))
    }

    fn error_literal(&mut self) -> Parsed {
        let kind = self
            .error_code()
            .ok_or_else(|| self.error("неизвестная ошибка", "unknown error value"))?;
        Ok(match kind {
            ErrorKind::Ref => Expr::BrokenReference(None),
            other => Expr::Error(other),
        })
    }

    fn error_code(&mut self) -> Option<ErrorKind> {
        let upper = self.rest().to_uppercase();
        let found = ErrorKind::ALL.into_iter().find_map(|kind| {
            [self.locale.error(kind), kind.code()]
                .into_iter()
                .find(|code| upper.starts_with(code))
                .map(|code| (kind, code.len()))
        })?;
        self.at += found.1;
        Some(found.0)
    }

    fn array(&mut self) -> Parsed {
        self.at += 1;
        let mut cells = Vec::new();
        let mut columns = None;
        let mut rows = 0;
        loop {
            let mut width = 0;
            loop {
                cells.push(self.array_item()?);
                width += 1;
                if !self.eat(self.locale.array_column()) {
                    break;
                }
            }
            rows += 1;
            if *columns.get_or_insert(width) != width {
                return Err(self.error(
                    "строки массива разной длины",
                    "array rows have different lengths",
                ));
            }
            if !self.eat(self.locale.array_row()) {
                break;
            }
        }
        self.expect('}')?;
        Ok(Expr::Array(ArrayLiteral {
            rows,
            columns: columns.unwrap_or(0),
            cells,
        }))
    }

    fn array_item(&mut self) -> Result<Value, ParseError> {
        self.skip_space();
        let negative = self.eat('-');
        if !negative {
            self.eat('+');
        }
        self.skip_space();
        let word = |parser: &Self, value: bool| {
            let literal = parser.locale.boolean(value);
            parser
                .rest()
                .get(..literal.len())
                .is_some_and(|text| text.to_uppercase() == literal)
                .then_some(literal.len())
        };
        match self.peek() {
            Some('"') if !negative => match self.string()? {
                Expr::Text(text) => Ok(Value::from(text)),
                _ => Err(self.error("неверная константа массива", "invalid array constant")),
            },
            Some('#') if !negative => self
                .error_code()
                .map(Value::Error)
                .ok_or_else(|| self.error("неизвестная ошибка", "unknown error value")),
            Some(c) if c.is_ascii_digit() || c == self.locale.decimal() => match self.number()? {
                Expr::Number(number) => Ok(Value::Number(if negative { -number } else { number })),
                _ => Err(self.error("неверная константа массива", "invalid array constant")),
            },
            _ if !negative => {
                for value in [true, false] {
                    if let Some(length) = word(self, value) {
                        self.at += length;
                        return Ok(Value::Bool(value));
                    }
                }
                Err(self.error(
                    "в массиве допустимы только константы",
                    "only constants are allowed in an array",
                ))
            }
            _ => Err(self.error(
                "в массиве допустимы только константы",
                "only constants are allowed in an array",
            )),
        }
    }

    /// Длина префикса листа вместе с восклицательным знаком.
    fn sheet_prefix(&self) -> Option<(SheetSpec, usize)> {
        let rest = self.rest();
        if let Some(body) = rest.strip_prefix('\'') {
            let mut name = String::new();
            let mut symbols = body.char_indices().peekable();
            while let Some((at, symbol)) = symbols.next() {
                if symbol != '\'' {
                    name.push(symbol);
                    continue;
                }
                if symbols.next_if(|(_, next)| *next == '\'').is_some() {
                    name.push('\'');
                    continue;
                }
                let after = 1 + at + 1;
                return rest[after..]
                    .starts_with('!')
                    .then(|| (split_sheet_spec(&name), after + 1));
            }
            return None;
        }
        let book = match rest.strip_prefix('[') {
            Some(body) => body.find(']').map(|end| end + 2)?,
            None => 0,
        };
        let length = rest[book..]
            .find(|c: char| !(is_word(c) || matches!(c, '_' | '.' | ':' | '\\' | '?')))
            .map_or(rest.len(), |end| book + end);
        let name = &rest[..length];
        if !rest[length..].starts_with('!') || (length == 0) {
            return None;
        }
        // `A1:B2!` не бывает именем листа, а `Лист1:Лист3!` — трёхмерная ссылка.
        (name.matches(':').count() <= 1).then(|| (split_sheet_spec(name), length + 1))
    }

    fn has_sheet_prefix(&self) -> bool {
        self.sheet_prefix().is_some()
    }

    fn reference(&mut self) -> Result<Option<Expr>, ParseError> {
        let start = self.at;
        let sheets = match self.sheet_prefix() {
            Some((spec, length)) => {
                self.at += length;
                Some(spec)
            }
            None => None,
        };
        if sheets.is_some() && self.peek() == Some('#') {
            return match self.error_code() {
                Some(ErrorKind::Ref) => Ok(Some(Expr::BrokenReference(sheets))),
                _ => Err(self.error(
                    "после имени листа ожидалась ссылка",
                    "a reference is expected after the sheet name",
                )),
            };
        }
        if let Some((first, end)) = self.corners() {
            return Ok(Some(Expr::Reference(RangeRef {
                sheets,
                start: first,
                end,
            })));
        }
        if sheets.is_some() {
            return self.name_or_call(sheets).map(Some);
        }
        self.at = start;
        Ok(None)
    }

    /// Разбирает один или два угла. Продвигает позицию только при успехе.
    fn corners(&mut self) -> Option<(Corner, Option<Corner>)> {
        let start = self.at;
        let Some(first) = self.corner() else {
            self.at = start;
            return None;
        };
        let after_first = self.at;
        if self.peek() == Some(':') {
            self.at += 1;
            if let Some(second) = self.corner()
                && first.row.is_some() == second.row.is_some()
                && first.column.is_some() == second.column.is_some()
            {
                return Some((first, Some(second)));
            }
            self.at = after_first;
        }
        let complete = first.row.is_some() && first.column.is_some();
        if complete || self.style == RefStyle::R1C1 {
            return Some((first, None));
        }
        self.at = start;
        None
    }

    fn corner(&mut self) -> Option<Corner> {
        let corner = match self.style {
            RefStyle::A1 => self.corner_a1()?,
            RefStyle::R1C1 => self.corner_r1c1()?,
        };
        // За адресом не может сразу идти буква, цифра или скобка вызова. Точка
        // с именем после полного адреса — это поле: `A2.Team`.
        let has_field = self.style == RefStyle::A1
            && corner.row.is_some()
            && corner.column.is_some()
            && self.starts_field();
        let blocked = self
            .peek()
            .is_some_and(|c| is_word(c) || matches!(c, '_' | '(' | '\\' | '?' | '!'))
            || (self.peek() == Some('.')
                && !has_field
                && self.rest()[1..].starts_with(|c: char| is_word(c)));
        (!blocked).then_some(corner)
    }

    fn corner_a1(&mut self) -> Option<Corner> {
        let dollar = |parser: &mut Self| {
            let found = parser.peek() == Some('$');
            parser.at += usize::from(found);
            found
        };
        let first_absolute = dollar(self);
        let letters = self.take_while(|c| c.is_ascii_alphabetic());
        if letters.is_empty() {
            let row = self.row_number()?;
            return Some(Corner {
                row: Some(Axis {
                    index: row,
                    absolute: first_absolute,
                }),
                column: None,
            });
        }
        let column = Some(Axis {
            index: parse_column(letters)?,
            absolute: first_absolute,
        });
        let before = self.at;
        let row_absolute = dollar(self);
        match self.row_number() {
            Some(row) => Some(Corner {
                row: Some(Axis {
                    index: row,
                    absolute: row_absolute,
                }),
                column,
            }),
            None if row_absolute => None,
            None => {
                self.at = before;
                Some(Corner { row: None, column })
            }
        }
    }

    fn row_number(&mut self) -> Option<u32> {
        let digits = self.take_while(|c| c.is_ascii_digit());
        let row: u32 = digits.parse().ok()?;
        (1..=MAX_ROWS).contains(&row).then(|| row - 1)
    }

    fn corner_r1c1(&mut self) -> Option<Corner> {
        let row = self.axis_r1c1('R', self.origin.row, MAX_ROWS)?;
        let column = self.axis_r1c1('C', self.origin.column, MAX_COLUMNS)?;
        (row.is_some() || column.is_some()).then_some(Corner { row, column })
    }

    #[allow(clippy::option_option)]
    fn axis_r1c1(&mut self, letter: char, origin: u32, limit: u32) -> Option<Option<Axis>> {
        if !self
            .peek()
            .is_some_and(|c| c.to_ascii_uppercase() == letter)
        {
            return Some(None);
        }
        self.at += 1;
        if self.peek() == Some('[') {
            let end = self.rest().find(']')?;
            let shift: i64 = self.rest()[1..end].parse().ok()?;
            self.at += end + 1;
            let index = (i64::from(origin) + shift).rem_euclid(i64::from(limit));
            return Some(Some(Axis {
                index: index as u32,
                absolute: false,
            }));
        }
        let digits = self.take_while(|c| c.is_ascii_digit());
        if digits.is_empty() {
            return Some(Some(Axis {
                index: origin,
                absolute: false,
            }));
        }
        let index: u32 = digits.parse().ok()?;
        (1..=limit).contains(&index).then(|| {
            Some(Axis {
                index: index - 1,
                absolute: true,
            })
        })
    }

    fn take_while(&mut self, accept: impl Fn(char) -> bool) -> &'a str {
        let rest = self.rest();
        let length = rest.find(|c| !accept(c)).unwrap_or(rest.len());
        self.at += length;
        &rest[..length]
    }

    fn name_or_call(&mut self, sheets: Option<SheetSpec>) -> Parsed {
        let start = self.at;
        let first = self.peek();
        if !first.is_some_and(|c| c.is_alphabetic() || matches!(c, '_' | '\\')) {
            return Err(match first {
                Some(symbol) => self.error_at(symbol, "неожиданный символ", "unexpected character"),
                None => self.error("выражение оборвано", "the expression is incomplete"),
            });
        }
        let name = self.take_while(|c| is_word(c) || matches!(c, '_' | '.' | '\\' | '?'));
        if self.peek() == Some('(') {
            self.at += 1;
            let canonical = self.locale.canonical_function(name);
            // Префикс _xlpm. отмечает параметр LAMBDA, а не функцию каталога.
            let is_parameter = name.to_ascii_lowercase().starts_with("_xlpm.");
            // В файле Excel уже различил ссылку на имя и значение _xleta.
            let typed = sheets.is_none() && !name.starts_with('_');
            let mut arguments = self.arguments(typed.then_some(&canonical))?;
            if sheets.is_none() && !is_parameter && catalog::find(&canonical).is_some() {
                if canonical == "LAMBDA" {
                    restore_optional_parameters(&mut arguments);
                }
                return Ok(Expr::Call(canonical, arguments));
            }
            // Так Excel записывал обращение к полю в файлах до FIELDVALUE.
            if sheets.is_none()
                && canonical == "_FV"
                && let [value, Expr::Text(name)] = &arguments[..]
            {
                return Ok(field::field(value.clone(), name));
            }
            let callee = Expr::Name {
                sheets,
                name: clean_name(name),
            };
            return Ok(Expr::Invoke(Box::new(callee), arguments));
        }
        if sheets.is_none() && self.peek() == Some('[') {
            return self.structured(Some(name.to_owned()));
        }
        if sheets.is_none() {
            if let Some(function) = function_value::stored(name) {
                return Ok(function);
            }
            let upper = name.to_uppercase();
            for value in [true, false] {
                if upper == self.locale.boolean(value) || upper == Language::English.boolean(value)
                {
                    return Ok(Expr::Bool(value));
                }
            }
            // Переменная LET или LAMBDA с полем: `LET(x,A1,x.Price)`.
            if let Some((base, path)) = clean_name(name).split_once('.')
                && self.parameters.contains(base)
                && !path.split('.').any(str::is_empty)
            {
                let base = Expr::Name {
                    sheets,
                    name: base.to_owned(),
                };
                return Ok(field::path(base, path));
            }
        }
        if name.ends_with('.') {
            self.at = start;
            return Err(self.error("неверное имя", "invalid name"));
        }
        Ok(Expr::Name {
            sheets,
            name: clean_name(name),
        })
    }

    fn arguments(&mut self, owner: Option<&str>) -> Result<Vec<Expr>, ParseError> {
        let mut output = Vec::new();
        if self.eat(')') {
            return Ok(output);
        }
        let depth = self.parameters.depth();
        loop {
            self.skip_space();
            let next = self.peek();
            if next == Some(self.locale.list()) || next == Some(')') {
                output.push(Expr::Missing);
            } else {
                output.push(self.comparison()?);
            }
            let last = self.eat(')');
            if let Some(owner) = owner {
                self.parameters
                    .argument(owner, &mut output, last, self.locale);
            }
            if last {
                self.parameters.restore(depth);
                return Ok(output);
            }
            if !self.eat(self.locale.list()) {
                return Err(self.error(
                    "ожидался разделитель аргументов или закрывающая скобка",
                    "an argument separator or closing parenthesis is expected",
                ));
            }
            if output.len() > 255 {
                return Err(self.error("больше 255 аргументов", "more than 255 arguments"));
            }
        }
    }

    fn structured(&mut self, table: Option<String>) -> Parsed {
        self.expect('[')?;
        let mut reference = StructuredRef {
            table,
            items: Vec::new(),
            columns: None,
        };
        if self.eat(']') {
            return Ok(Expr::Structured(reference));
        }
        if self.eat('@') {
            reference.items.push(StructuredItem::ThisRow);
            if self.eat(']') {
                return Ok(Expr::Structured(reference));
            }
        }
        self.skip_space();
        if self.peek() == Some('[') {
            loop {
                self.expect('[')?;
                let content = self.bracket_content()?;
                match structured_item(&content) {
                    Some(item) => reference.items.push(item),
                    None => {
                        let last = if self.eat(':') {
                            self.expect('[')?;
                            Some(self.bracket_content()?)
                        } else {
                            None
                        };
                        reference.columns = Some((content, last));
                    }
                }
                if !self.eat(',') && !self.eat(self.locale.list()) {
                    break;
                }
            }
            self.expect(']')?;
        } else {
            let content = self.bracket_content()?;
            match structured_item(&content) {
                Some(item) => reference.items.push(item),
                None => reference.columns = Some((content, None)),
            }
        }
        Ok(Expr::Structured(reference))
    }

    /// Читает до закрывающей скобки. Апостроф экранирует следующий символ.
    fn bracket_content(&mut self) -> Result<String, ParseError> {
        let mut output = String::new();
        let mut symbols = self.rest().char_indices();
        while let Some((at, symbol)) = symbols.next() {
            match symbol {
                ']' => {
                    self.at += at + 1;
                    return Ok(output);
                }
                '\'' => match symbols.next() {
                    Some((_, escaped)) => output.push(escaped),
                    None => break,
                },
                other => output.push(other),
            }
        }
        Err(self.error(
            "не закрыта скобка ссылки на таблицу",
            "missing closing bracket in a table reference",
        ))
    }
}

fn structured_item(text: &str) -> Option<StructuredItem> {
    match text.to_uppercase().as_str() {
        "#ALL" | "#ВСЕ" => Some(StructuredItem::All),
        "#DATA" | "#ДАННЫЕ" => Some(StructuredItem::Data),
        "#HEADERS" | "#ЗАГОЛОВКИ" => Some(StructuredItem::Headers),
        "#TOTALS" | "#ИТОГИ" => Some(StructuredItem::Totals),
        "#THIS ROW" | "#ЭТА СТРОКА" => Some(StructuredItem::ThisRow),
        _ => None,
    }
}

/// В XLSX необязательный параметр объявлен как _xlop.b, а в теле
/// используется как _xlpm.b. Учитываем префикс только в списке параметров.
fn restore_optional_parameters(arguments: &mut [Expr]) {
    let Some((_, parameters)) = arguments.split_last_mut() else {
        return;
    };
    for parameter in parameters {
        if let Expr::Name { sheets: None, name } = parameter
            && let Some((prefix, plain)) = name.split_once('.')
            && prefix.eq_ignore_ascii_case("_xlop")
            && !plain.is_empty()
        {
            *parameter = Expr::Structured(StructuredRef {
                table: None,
                items: Vec::new(),
                columns: Some((plain.to_owned(), None)),
            });
        }
    }
}

fn clean_name(name: &str) -> String {
    let upper = name.to_uppercase();
    let plain = strip_file_prefix(&upper);
    let skipped = upper.len() - plain.len();
    // Префиксы состоят из ASCII, поэтому длина в исходном написании совпадает.
    name.get(skipped..).unwrap_or(name).to_owned()
}

fn split_sheet_spec(text: &str) -> SheetSpec {
    let (book, sheets) = match (text.rfind('['), text.rfind(']')) {
        (Some(open), Some(close)) if open < close => {
            // `'C:\папка\[Книга.xlsx]Лист'` хранит путь перед скобкой.
            let book = format!("{}{}", &text[..open], &text[open + 1..close]);
            (Some(book), &text[close + 1..])
        }
        _ => (None, text),
    };
    let (first, last) = match sheets.split_once(':') {
        Some((first, last)) => (first, Some(last.to_owned())),
        None => (sheets, None),
    };
    SheetSpec {
        book,
        first: first.to_owned(),
        last,
    }
}

/// У чего бывают поля. Точка после числа или текста — ошибка записи.
fn may_have_fields(expr: &Expr) -> bool {
    may_be_reference(expr) || matches!(expr, Expr::Call(..) | Expr::Paren(_))
}

fn may_be_reference(expr: &Expr) -> bool {
    match expr {
        Expr::Reference(_)
        | Expr::BrokenReference(_)
        | Expr::Name { .. }
        | Expr::Structured(_)
        | Expr::Spill(_)
        | Expr::Invoke(..) => true,
        Expr::Binary(op, ..) => matches!(
            op,
            BinaryOp::Range | BinaryOp::Intersection | BinaryOp::Union
        ),
        Expr::Paren(inner) => may_be_reference(inner),
        Expr::Call(name, _) => matches!(
            name.as_str(),
            "INDEX"
                | "OFFSET"
                | "INDIRECT"
                | "CHOOSE"
                | "IF"
                | "IFS"
                | "SWITCH"
                | "XLOOKUP"
                | "TAKE"
                | "DROP"
                | "LET"
                | "TRIMRANGE"
        ),
        _ => false,
    }
}

/// В записи числовой константы Excel оставляет 15 значащих цифр
/// без округления. Показатель степени и результаты вычислений не меняем.
fn literal_digits(source: String) -> String {
    if source.len() <= 15 {
        return source;
    }
    let mut significant = 0;
    let mut output = String::with_capacity(source.len());
    for (index, ch) in source.char_indices() {
        if matches!(ch, 'e' | 'E') {
            output.push_str(&source[index..]);
            break;
        }
        if ch.is_ascii_digit() && (significant != 0 || ch != '0') {
            significant += 1;
        }
        output.push(if significant > 15 && ch != '.' {
            '0'
        } else {
            ch
        });
    }
    output
}

/// Знак имени. Срединную точку японских слов Excel тоже пишет без кавычек.
fn is_word(sign: char) -> bool {
    sign.is_alphanumeric() || matches!(sign, '\u{30FB}' | '\u{FF65}')
}
