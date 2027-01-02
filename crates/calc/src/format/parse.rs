mod local_text;

use ro_i18n::Language;

use crate::syntax::FormulaLocale;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Color {
    Black,
    Blue,
    Cyan,
    Green,
    Magenta,
    Red,
    White,
    Yellow,
    /// Номер в палитре книги, от 1 до 56.
    Indexed(u8),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Unit {
    Year,
    BuddhistYear,
    Era,
    Month,
    Day,
    Hour,
    Minute,
    Second,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Half {
    Full,
    Letter(char, char),
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Token {
    /// `0`, `#` или `?`.
    Digit(char),
    Point,
    Group,
    Percent,
    /// `E+` или `E-`: знак степени, как он записан, и нужен ли плюс.
    Exponent(char, bool),
    Slash,
    Literal(String),
    General,
    Text,
    /// Пробел шириной с символ.
    Skip(char),
    /// Повтор символа до края ячейки.
    Fill(char),
    Date(Unit, usize),
    /// Время, накопленное сверх суток: `[h]`.
    Elapsed(Unit, usize),
    /// Доли секунды.
    Fraction(usize),
    /// Половина дня. Короткая запись `A/P` сохраняет регистр каждой буквы.
    Half(Half),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Condition {
    operator: Operator,
    bound: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Operator {
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    Equal,
    NotEqual,
}

impl Condition {
    fn holds(self, value: f64) -> bool {
        match self.operator {
            Operator::Less => value < self.bound,
            Operator::LessEqual => value <= self.bound,
            Operator::Greater => value > self.bound,
            Operator::GreaterEqual => value >= self.bound,
            Operator::Equal => value == self.bound,
            Operator::NotEqual => value != self.bound,
        }
    }
}

/// Явный календарь в локальной маске функции ТЕКСТ.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Calendar {
    Gregorian,
    Hijri,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct Section {
    pub calendar: Option<Calendar>,
    pub tokens: Vec<Token>,
    pub color: Option<Color>,
    pub condition: Option<Condition>,
    /// Код локали в скобках, например 0x419 в `[$-419]`.
    pub locale: Option<u32>,
    /// Маска функции ТЕКСТ в русском Excel для Mac.
    pub mac_mask: bool,
}

impl Section {
    pub fn language(&self) -> Option<Language> {
        match self.locale? & 0x3FF {
            0x19 => Some(Language::Russian),
            0x09 => Some(Language::English),
            _ => None,
        }
    }

    pub fn genitive(&self) -> bool {
        self.locale.is_some_and(|code| code & 0xF000 == 0xF000)
    }

    pub fn is_date(&self) -> bool {
        self.tokens.iter().any(|token| {
            matches!(
                token,
                Token::Date(..) | Token::Elapsed(..) | Token::Half(_) | Token::Fraction(_)
            )
        })
    }
}

/// Разобранный код формата.
#[derive(Debug, Clone, PartialEq)]
pub struct FormatCode {
    pub(super) sections: Vec<Section>,
}

impl FormatCode {
    /// Разбирает код. В файле язык записи всегда английский, в функции TEXT он
    /// зависит от профиля приложения. Для TEXT есть отдельная проверка `for_text`.
    pub fn parse(code: &str, language: Language) -> Self {
        let sections = split_sections(code)
            .into_iter()
            .map(|text| Parser::new(text, language).section())
            .collect();
        Self { sections }
    }

    pub(super) fn text_section(&self) -> Option<&Section> {
        let explicit = self.sections.get(3).or_else(|| {
            self.sections
                .last()
                .filter(|section| section.tokens.contains(&Token::Text))
        });
        explicit.or_else(|| {
            self.sections
                .first()
                .filter(|section| section.tokens.contains(&Token::General))
        })
    }

    /// Выбирает раздел и число, которое он показывает.
    pub(super) fn section_for(&self, value: f64) -> (Option<&Section>, f64) {
        // Конечный раздел с @ в локальной маске относится только к
        // тексту. В «0;@» отрицательное число остаётся в первом разделе.
        let sections = match self.sections.as_slice() {
            [numbers @ .., last] if last.mac_mask && last.tokens.contains(&Token::Text) => numbers,
            all => all,
        };
        let sections = &sections[..sections.len().min(3)];
        if sections.iter().any(|section| section.condition.is_some()) {
            for (index, section) in sections.iter().enumerate() {
                let fits = match section.condition {
                    Some(condition) => condition.holds(value),
                    // Раздел без условия берёт всё оставшееся.
                    None => index > 0,
                };
                if fits {
                    return (Some(section), if index > 0 { value.abs() } else { value });
                }
            }
            return (
                sections.last().filter(|last| last.condition.is_none()),
                value,
            );
        }
        match sections {
            [] => (None, value),
            [only] => (Some(only), value),
            [main, negative, ..] if value < 0.0 => {
                let _ = main;
                (Some(negative), -value)
            }
            [_, _, zero] if value == 0.0 => (Some(zero), value),
            [main, ..] => (Some(main), value),
        }
    }
}

/// Делит код по точкам с запятой вне кавычек, скобок и экранирования.
fn split_sections(code: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let (mut start, mut quoted, mut bracket, mut escaped) = (0, false, false, false);
    for (at, symbol) in code.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match symbol {
            '"' => quoted = !quoted,
            _ if quoted => {}
            '\\' | '_' | '*' => escaped = true,
            '[' => bracket = true,
            ']' => bracket = false,
            ';' if !bracket => {
                parts.push(&code[start..at]);
                start = at + 1;
            }
            _ => {}
        }
    }
    parts.push(&code[start..]);
    parts
}

struct Parser {
    symbols: Vec<char>,
    at: usize,
    language: Language,
    section: Section,
}

impl Parser {
    fn new(text: &str, language: Language) -> Self {
        Self {
            symbols: text.chars().collect(),
            at: 0,
            language,
            section: Section::default(),
        }
    }

    fn rest_starts(&self, word: &str) -> bool {
        let mut at = self.at;
        word.chars().all(|wanted| {
            let found = self
                .symbols
                .get(at)
                .is_some_and(|symbol| symbol.to_lowercase().eq(wanted.to_lowercase()));
            at += 1;
            found
        })
    }

    fn literal(&mut self, text: impl Into<String>) {
        let text = text.into();
        if let Some(Token::Literal(last)) = self.section.tokens.last_mut() {
            last.push_str(&text);
        } else {
            self.section.tokens.push(Token::Literal(text));
        }
    }

    fn section(mut self) -> Section {
        while let Some(symbol) = self.symbols.get(self.at).copied() {
            self.step(symbol, unit_of);
        }
        resolve_minutes(&mut self.section.tokens);
        self.section
    }

    fn step(&mut self, symbol: char, unit_of: fn(char) -> Option<Unit>) {
        for word in ["General", "Основной", "Standard"] {
            if self.rest_starts(word) {
                self.at += word.chars().count();
                self.section.tokens.push(Token::General);
                return;
            }
        }
        for (word, long) in [("AM/PM", true), ("A/P", false)] {
            if self.rest_starts(word) {
                let half = if long {
                    Half::Full
                } else {
                    Half::Letter(self.symbols[self.at], self.symbols[self.at + 2])
                };
                self.at += word.chars().count();
                self.section.tokens.push(Token::Half(half));
                return;
            }
        }
        self.at += 1;
        let decimal = self.language.decimal();
        let group = self.language.pick(' ', ',');
        match symbol {
            '"' => {
                let start = self.at;
                while self.symbols.get(self.at).is_some_and(|c| *c != '"') {
                    self.at += 1;
                }
                let text: String = self.symbols[start..self.at].iter().collect();
                self.at += 1;
                self.literal(text);
            }
            '\\' => {
                if let Some(next) = self.symbols.get(self.at).copied() {
                    self.at += 1;
                    self.literal(next);
                }
            }
            '_' => {
                let next = self.symbols.get(self.at).copied().unwrap_or(' ');
                self.at += 1;
                self.section.tokens.push(Token::Skip(next));
            }
            '*' => {
                let next = self.symbols.get(self.at).copied().unwrap_or(' ');
                self.at += 1;
                self.section.tokens.push(Token::Fill(next));
            }
            '[' => self.bracket(),
            '0' | '#' | '?' => self.section.tokens.push(Token::Digit(symbol)),
            '%' => self.section.tokens.push(Token::Percent),
            '@' => self.section.tokens.push(Token::Text),
            '/' if self.has_digits() => self.section.tokens.push(Token::Slash),
            'E' | 'e'
                if self.has_digits() && matches!(self.symbols.get(self.at), Some('+' | '-')) =>
            {
                let plus = self.symbols[self.at] == '+';
                self.at += 1;
                self.section.tokens.push(Token::Exponent(symbol, plus));
            }
            _ if symbol == decimal => self.decimal(),
            _ if (symbol == group || (group == ' ' && symbol == '\u{A0}'))
                && self.between_digits() =>
            {
                self.section.tokens.push(Token::Group);
            }
            _ => match unit_of(symbol) {
                Some(unit) => {
                    let mut count = 1;
                    while self.symbols.get(self.at).copied().and_then(unit_of) == Some(unit) {
                        count += 1;
                        self.at += 1;
                    }
                    self.section.tokens.push(Token::Date(unit, count));
                }
                None => self.literal(symbol),
            },
        }
    }

    fn has_digits(&self) -> bool {
        self.section
            .tokens
            .iter()
            .any(|token| matches!(token, Token::Digit(_)))
    }

    /// Разделитель разрядов стоит после цифры. Пробел в русской записи отделяет
    /// и единицы измерения, поэтому после него тоже нужна цифра или конец числа.
    fn between_digits(&self) -> bool {
        let before = matches!(
            self.section.tokens.last(),
            Some(Token::Digit(_) | Token::Group)
        );
        let next = self.symbols.get(self.at);
        let after = matches!(next, Some('0' | '#' | '?'));
        before && (self.language == Language::English || after)
    }

    fn decimal(&mut self) {
        let after_seconds = matches!(
            self.section.tokens.last(),
            Some(Token::Date(Unit::Second, _) | Token::Elapsed(Unit::Second, _))
        );
        if after_seconds && self.symbols.get(self.at) == Some(&'0') {
            let start = self.at;
            while self.symbols.get(self.at) == Some(&'0') {
                self.at += 1;
            }
            self.section.tokens.push(Token::Fraction(self.at - start));
        } else if self
            .section
            .tokens
            .iter()
            .any(|token| matches!(token, Token::Date(..)))
        {
            self.literal(self.language.decimal());
        } else {
            self.section.tokens.push(Token::Point);
        }
    }

    fn bracket(&mut self) {
        let start = self.at;
        while self.symbols.get(self.at).is_some_and(|c| *c != ']') {
            self.at += 1;
        }
        let body: String = self.symbols[start..self.at].iter().collect();
        self.at += 1;
        if let Some(currency) = body.strip_prefix('$') {
            let (symbol, locale) = currency.split_once('-').unwrap_or((currency, ""));
            if !symbol.is_empty() {
                self.literal(symbol);
            }
            if let Ok(code) = u32::from_str_radix(locale, 16) {
                self.section.locale = Some(code);
            }
            return;
        }
        if let Some(condition) = parse_condition(&body, self.language) {
            self.section.condition = Some(condition);
            return;
        }
        if let Some(color) = parse_color(&body) {
            self.section.color = Some(color);
            return;
        }
        let mut symbols = body.chars();
        if let Some(unit) = symbols.next().and_then(unit_of)
            && symbols.all(|symbol| unit_of(symbol) == Some(unit))
        {
            let unit = if unit == Unit::Month {
                Unit::Minute
            } else {
                unit
            };
            self.section
                .tokens
                .push(Token::Elapsed(unit, body.chars().count()));
        }
    }
}

fn unit_of(symbol: char) -> Option<Unit> {
    Some(match symbol {
        'y' | 'Y' | 'Г' | 'г' | 'e' => Unit::Year,
        'm' | 'M' | 'М' | 'м' => Unit::Month,
        'd' | 'D' | 'Д' | 'д' => Unit::Day,
        'h' | 'H' | 'Ч' | 'ч' => Unit::Hour,
        's' | 'S' | 'С' | 'с' => Unit::Second,
        _ => return None,
    })
}

/// `m` рядом с часами или секундами означает минуты.
fn resolve_minutes(tokens: &mut [Token]) {
    let is_time = |token: &Token, unit: Unit| matches!(token, Token::Date(found, _) | Token::Elapsed(found, _) if *found == unit);
    let significant: Vec<usize> = (0..tokens.len())
        .filter(|index| matches!(tokens[*index], Token::Date(..) | Token::Elapsed(..)))
        .collect();
    for (place, index) in significant.iter().enumerate() {
        let Token::Date(Unit::Month, count) = tokens[*index] else {
            continue;
        };
        let after_hour = place > 0
            && [Unit::Hour, Unit::Second]
                .iter()
                .any(|unit| is_time(&tokens[significant[place - 1]], *unit));
        let before_second = significant
            .get(place + 1)
            .is_some_and(|next| is_time(&tokens[*next], Unit::Second));
        if count <= 2 && (after_hour || before_second) {
            tokens[*index] = Token::Date(Unit::Minute, count);
        }
    }
}

fn parse_condition(body: &str, language: Language) -> Option<Condition> {
    let operators = [
        ("<=", Operator::LessEqual),
        (">=", Operator::GreaterEqual),
        ("<>", Operator::NotEqual),
        ("<", Operator::Less),
        (">", Operator::Greater),
        ("=", Operator::Equal),
    ];
    let (operator, rest) = operators
        .iter()
        .find_map(|(sign, operator)| body.strip_prefix(sign).map(|rest| (*operator, rest)))?;
    let bound = rest.trim().replace(language.decimal(), ".").parse().ok()?;
    Some(Condition { operator, bound })
}

fn parse_color(body: &str) -> Option<Color> {
    let lower = body.to_lowercase();
    Some(match lower.as_str() {
        "black" | "чёрный" | "черный" => Color::Black,
        "blue" | "синий" => Color::Blue,
        "cyan" | "голубой" => Color::Cyan,
        "green" | "зелёный" | "зеленый" => Color::Green,
        "magenta" | "фиолетовый" => Color::Magenta,
        "red" | "красный" => Color::Red,
        "white" | "белый" => Color::White,
        "yellow" | "жёлтый" | "желтый" => Color::Yellow,
        _ => {
            let number = lower.strip_prefix("color").or(lower.strip_prefix("цвет"))?;
            let index: u8 = number.trim().parse().ok()?;
            (1..=56).contains(&index).then_some(Color::Indexed(index))?
        }
    })
}
