//! Счётчики: номера разделов, формул и пунктов.

use std::rc::Rc;

use crate::engine::Engine;
use crate::token::{Kind, Token, plain, source, trim};

/// Больше сбросов подряд не бывает: дальше счётчики сбрасывают друг друга.
const MAX_CHAIN: usize = 32;

#[derive(Debug, Clone, Default)]
pub(crate) struct Counter {
    pub value: i64,
    /// Счётчики, которые начинаются заново вместе с этим.
    pub resets: Vec<Rc<str>>,
}

/// Чем записан номер.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Digits {
    Arabic,
    LowerRoman,
    UpperRoman,
    LowerLetter,
    UpperLetter,
    LowerRussian,
    UpperRussian,
    Sign,
}

/// Русский алфавит без букв, которыми не нумеруют.
const RUSSIAN: &str = "абвгдежзиклмнопрстуфхцчшщэюя";
const SIGNS: [&str; 9] = ["∗", "†", "‡", "§", "¶", "‖", "∗∗", "††", "‡‡"];

impl Digits {
    pub fn of(name: &str) -> Option<Self> {
        Some(match name {
            "arabic" => Self::Arabic,
            "roman" => Self::LowerRoman,
            "Roman" => Self::UpperRoman,
            "alph" => Self::LowerLetter,
            "Alph" => Self::UpperLetter,
            "asbuk" => Self::LowerRussian,
            "Asbuk" => Self::UpperRussian,
            "fnsymbol" => Self::Sign,
            _ => return None,
        })
    }

    pub fn write(self, value: i64) -> String {
        let index = usize::try_from(value - 1).ok();
        let letter = |all: &str| {
            let found = index.and_then(|index| all.chars().nth(index));
            found.map_or_else(|| value.to_string(), String::from)
        };
        match self {
            Self::Arabic => value.to_string(),
            Self::LowerRoman => roman(value),
            Self::UpperRoman => roman(value).to_uppercase(),
            Self::LowerLetter => letter("abcdefghijklmnopqrstuvwxyz"),
            Self::UpperLetter => letter("ABCDEFGHIJKLMNOPQRSTUVWXYZ"),
            Self::LowerRussian => letter(RUSSIAN),
            Self::UpperRussian => letter(&RUSSIAN.to_uppercase()),
            Self::Sign => {
                let found = index.and_then(|index| SIGNS.get(index));
                found.map_or_else(|| value.to_string(), |sign| (*sign).to_owned())
            }
        }
    }
}

fn roman(value: i64) -> String {
    const PARTS: [(i64, &str); 13] = [
        (1000, "m"),
        (900, "cm"),
        (500, "d"),
        (400, "cd"),
        (100, "c"),
        (90, "xc"),
        (50, "l"),
        (40, "xl"),
        (10, "x"),
        (9, "ix"),
        (5, "v"),
        (4, "iv"),
        (1, "i"),
    ];
    if !(1..4000).contains(&value) {
        return value.to_string();
    }
    let mut left = value;
    let mut output = String::new();
    for (part, sign) in PARTS {
        while left >= part {
            output.push_str(sign);
            left -= part;
        }
    }
    output
}

impl Engine<'_> {
    pub(crate) fn count_command(&mut self, name: &str) -> bool {
        match name {
            "newcounter" => {
                let own: Rc<str> = self.name().into();
                let within = self.optional().map(|within| self.flat(&within));
                self.add_counter(own, within.as_deref());
            }
            "setcounter" | "addtocounter" => {
                let own = self.name();
                let value = self.required();
                let value = self.number(&value);
                let base = match name {
                    "setcounter" => 0,
                    _ => self.value(&own),
                };
                self.set(&own, base.saturating_add(value));
            }
            "stepcounter" => {
                let own = self.name();
                self.step(&own);
            }
            "refstepcounter" => {
                let own = self.name();
                self.step(&own);
                self.mark(&own);
            }
            "counterwithin" | "numberwithin" | "counterwithout" | "@addtoreset" => {
                self.star();
                let format = self.optional().map(|own| self.flat(&own));
                let (own, within) = (self.name(), self.name());
                self.tie(&own, &within, name, format);
            }
            "value" => {
                let own = self.name();
                let value = self.value(&own).to_string();
                self.write(&value);
            }
            "number" => {
                let value = self.quantity();
                self.write(&format!("{}", value.trunc()));
            }
            "romannumeral" => {
                let value = self.quantity();
                self.write(&roman(value as i64));
            }
            _ => {
                let Some(digits) = Digits::of(name) else {
                    return false;
                };
                let own = self.name();
                self.print(digits, &own);
            }
        }
        true
    }

    /// Номер счётчика. В шаблоне отметки списка вместо номера стоит место для
    /// него.
    fn print(&mut self, digits: Digits, name: &str) {
        let level = ["enumi", "enumii", "enumiii", "enumiv"]
            .iter()
            .position(|own| *own == name);
        if let (Some(template), Some(level)) = (&mut self.template, level) {
            template.push((level, digits));
            return self.write(&format!("%{}", level + 1));
        }
        // Номер страницы становится известен только после вёрстки.
        if name == "page" {
            return self.print_page(digits);
        }
        let text = digits.write(self.value(name));
        self.write(&text);
    }

    pub(crate) fn add_counter(&mut self, name: Rc<str>, within: Option<&str>) {
        let outer = within.and_then(|within| self.counters.get_mut(within));
        if let Some(outer) = outer {
            outer.resets.push(name.clone());
        }
        let body = [
            Token::command("arabic", self.place),
            Token::new(Kind::Open, self.place),
        ];
        let mut body = body.to_vec();
        body.extend(plain(&name, self.place));
        body.push(Token::new(Kind::Close, self.place));
        self.define_plain(&format!("the{name}"), body);
        self.counters.insert(name, Counter::default());
    }

    /// Счётчик начинается заново вместе с другим и печатается после него.
    pub(crate) fn tie(&mut self, name: &str, within: &str, how: &str, format: Option<String>) {
        if let Some(outer) = self.counters.get_mut(within) {
            outer.resets.retain(|own| &**own != name);
            if how != "counterwithout" {
                outer.resets.push(name.into());
            }
        }
        if how == "@addtoreset" {
            return;
        }
        let digits = format.unwrap_or_default();
        let digits = match digits.trim_start_matches('\\') {
            "" => "arabic",
            own => own,
        };
        let place = self.place;
        let mut body = Vec::new();
        if how != "counterwithout" {
            body.push(Token::command(&format!("the{within}"), place));
            body.extend(plain(".", place));
        }
        body.push(Token::command(digits, place));
        body.push(Token::new(Kind::Open, place));
        body.extend(plain(name, place));
        body.push(Token::new(Kind::Close, place));
        self.define_plain(&format!("the{name}"), body);
    }

    pub(crate) fn value(&self, name: &str) -> i64 {
        self.counters.get(name).map_or(0, |own| own.value)
    }

    pub(crate) fn set(&mut self, name: &str, value: i64) {
        if let Some(own) = self.counters.get_mut(name) {
            own.value = value;
        }
    }

    /// Следующий номер. Зависимые счётчики начинаются заново.
    pub(crate) fn step(&mut self, name: &str) {
        self.set(name, self.value(name).saturating_add(1));
        let mut waiting: Vec<Rc<str>> = match self.counters.get(name) {
            Some(own) => own.resets.clone(),
            None => return,
        };
        let mut left = MAX_CHAIN;
        while let Some(own) = waiting.pop().filter(|_| left > 0) {
            left -= 1;
            if let Some(own) = self.counters.get_mut(&own) {
                own.value = 0;
                waiting.extend(own.resets.iter().cloned());
            }
        }
    }

    /// Номер так, как его печатает `\the…`.
    pub(crate) fn shown(&mut self, name: &str) -> String {
        let token = Token::command(&format!("the{name}"), self.place);
        self.flat(&[token])
    }

    /// Метка дальше по тексту указывает на этот номер.
    pub(crate) fn mark(&mut self, name: &str) {
        let number = self.shown(name);
        let prefix = Token::command(&format!("p@{name}"), self.place);
        let prefix = match self.macros.contains_key(&*format!("p@{name}")) {
            true => self.flat(&[prefix]),
            false => String::new(),
        };
        self.scope.mark = Some((format!("{prefix}{number}"), name.into()));
    }

    /// Целое число: запись, счётчик или простое выражение.
    pub(crate) fn number(&mut self, tokens: &[Token]) -> i64 {
        let text = source(trim(tokens));
        if let Ok(value) = text.trim().parse() {
            return value;
        }
        self.amount(tokens) as i64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_written_like_in_latex() {
        assert_eq!(Digits::LowerRoman.write(1994), "mcmxciv");
        assert_eq!(Digits::UpperLetter.write(3), "C");
        assert_eq!(Digits::LowerRussian.write(4), "г");
        assert_eq!(Digits::LowerLetter.write(0), "0");
    }
}
