//! Длины. Считаются в пунктах TeX: в дюйме их 72,27.

use std::rc::Rc;

use crate::engine::{Engine, Undo};
use crate::token::{Kind, Token, source};

/// Двадцатых долей пункта в пункте TeX.
const TWIPS: f64 = 1440.0 / 72.27;
/// Дальше Word размеров не принимает.
const MAX_TWIPS: f64 = 31_680.0;

pub(crate) fn twips(points: f64) -> i32 {
    (points * TWIPS).clamp(-MAX_TWIPS, MAX_TWIPS).round() as i32
}

pub(crate) fn points(twips: i32) -> f64 {
    f64::from(twips) / TWIPS
}

/// Длины, которые есть в каждом документе, и их обычные значения.
pub(crate) const LENGTHS: [(&str, f64); 41] = [
    ("parskip", 0.0),
    ("columnsep", 10.0),
    ("topskip", 10.0),
    ("headheight", 12.0),
    ("headsep", 25.0),
    ("footskip", 30.0),
    ("hoffset", 0.0),
    ("voffset", 0.0),
    ("tabcolsep", 6.0),
    ("arrayrulewidth", 0.4),
    ("fboxsep", 3.0),
    ("fboxrule", 0.4),
    ("itemsep", 4.0),
    ("parsep", 4.0),
    ("topsep", 8.0),
    ("partopsep", 0.0),
    ("labelsep", 5.0),
    ("labelwidth", 20.0),
    ("leftmargin", 25.0),
    ("rightmargin", 0.0),
    ("listparindent", 0.0),
    ("itemindent", 0.0),
    ("abovedisplayskip", 10.0),
    ("belowdisplayskip", 10.0),
    ("abovedisplayshortskip", 0.0),
    ("belowdisplayshortskip", 6.0),
    ("abovecaptionskip", 10.0),
    ("belowcaptionskip", 0.0),
    ("textfloatsep", 20.0),
    ("floatsep", 12.0),
    ("intextsep", 12.0),
    ("marginparwidth", 65.0),
    ("marginparsep", 11.0),
    ("unitlength", 1.0),
    ("fill", 0.0),
    ("p@", 1.0),
    ("z@", 0.0),
    ("bigskipamount", 12.0),
    ("medskipamount", 6.0),
    ("smallskipamount", 3.0),
    ("emergencystretch", 0.0),
];

impl Engine<'_> {
    pub(crate) fn measure_command(&mut self, name: &str) -> bool {
        match name {
            "newlength" | "newdimen" | "newskip" => {
                let own = match name {
                    "newlength" => self.required().into_iter().next(),
                    _ => self.next(),
                };
                if let Some(own) = own.as_ref().and_then(Token::name) {
                    self.lengths.entry(own.clone()).or_insert(0.0);
                }
            }
            "setlength" | "addtolength" => {
                let own = self.required();
                let value = self.required();
                let value = self.amount(&value);
                if let Some(own) = own.first().and_then(Token::name).cloned() {
                    let base = match name {
                        "setlength" => 0.0,
                        _ => self.length(&own).unwrap_or(0.0),
                    };
                    self.set_length(own, base + value);
                }
            }
            "settowidth" | "settoheight" | "settodepth" => {
                let own = self.required();
                let text = self.required();
                let text = self.flat(&text);
                let width = match name {
                    "settowidth" => text.chars().count() as f64 * self.em() * 0.5,
                    "settoheight" => self.em() * 0.7,
                    _ => self.em() * 0.2,
                };
                if let Some(own) = own.first().and_then(Token::name).cloned() {
                    self.set_length(own, width);
                }
            }
            "the" => {
                let own = self.next();
                match own.as_ref().and_then(Token::name) {
                    Some(own) if &**own == "value" => {
                        let own = self.name();
                        let value = self.value(&own).to_string();
                        self.write(&value);
                    }
                    Some(own) => {
                        let value = self.length(own).unwrap_or(0.0);
                        self.write(&format!("{value}pt"));
                    }
                    None => {}
                }
            }
            // Присваивание в записи TeX: `\parindent=1cm`.
            _ if self.length(name).is_some() => {
                self.sign('=');
                let value = self.quantity();
                self.set_length(name.into(), value);
            }
            _ => return false,
        }
        true
    }

    pub(crate) fn set_length(&mut self, name: Rc<str>, value: f64) {
        let before = self.lengths.insert(name.clone(), value);
        self.undo.push(Undo::Length(name, before));
    }

    /// Значение длины по имени.
    pub(crate) fn length(&self, name: &str) -> Option<f64> {
        match name {
            "linewidth" | "hsize" => Some(points(self.width())),
            "columnwidth" => Some(points(self.scope.width)),
            "baselineskip" => Some(self.size() * 1.2),
            _ => self.lengths.get(name).copied(),
        }
    }

    /// Ширина строки с учётом отступов.
    pub(crate) fn width(&self) -> i32 {
        (self.scope.width - self.scope.start - self.scope.end).max(200)
    }

    pub(crate) fn em(&self) -> f64 {
        self.size()
    }

    /// Длина или число из аргумента: `0.5\textwidth - 2cm`, `3em plus 1fil`.
    pub(crate) fn amount(&mut self, tokens: &[Token]) -> f64 {
        if tokens.is_empty() || !self.descend() {
            return 0.0;
        }
        let mut inner = tokens.to_vec();
        inner.push(Token::new(Kind::Stop, self.place));
        self.mouth.push(inner);
        let mut total = 0.0;
        let mut sign = 1.0;
        loop {
            total += sign * self.quantity();
            // Растяжимость и всё, что не выражение, в счёт не идёт.
            sign = match self.next().map(|token| token.kind) {
                Some(Kind::Char('+')) => 1.0,
                Some(Kind::Char('-')) => -1.0,
                Some(Kind::Char('*')) => {
                    total *= self.quantity();
                    break;
                }
                Some(Kind::Char('/')) => {
                    let by = self.quantity();
                    if by != 0.0 {
                        total /= by;
                    }
                    break;
                }
                Some(Kind::Stop) => {
                    self.mouth.back(Token::new(Kind::Stop, self.place));
                    break;
                }
                Some(Kind::Space) => continue,
                _ => break,
            };
        }
        self.until(|_| false);
        self.next();
        self.depth -= 1;
        if total.is_finite() { total } else { 0.0 }
    }

    /// Одно число или длина прямо из текста.
    pub(crate) fn quantity(&mut self) -> f64 {
        let mut digits = String::new();
        while let Some(token) = self.next() {
            match &token.kind {
                Kind::Char('-') if digits.is_empty() => digits.push('-'),
                Kind::Char('+') if digits.is_empty() => {}
                Kind::Char(one) if one.is_ascii_digit() || *one == '.' => digits.push(*one),
                Kind::Char(',') if digits.ends_with(|last: char| last.is_ascii_digit()) => {
                    digits.push('.');
                }
                Kind::Space if digits.is_empty() || digits == "-" => {}
                Kind::Command(name) => {
                    let factor = factor(&digits);
                    if let Some(value) = self.length(name) {
                        return factor * value;
                    }
                    let name = name.clone();
                    match &*name {
                        "value" => {
                            let own = self.name();
                            return factor * self.value(&own) as f64;
                        }
                        "dimexpr" | "numexpr" | "glueexpr" | "relax" | "the" => {}
                        "real" | "ratio" => {
                            let own = self.required();
                            return factor * self.amount(&own);
                        }
                        _ => {
                            if !self.expand(&token) {
                                self.mouth.back(token);
                                return self::factor(&digits) * f64::from(!digits.is_empty());
                            }
                        }
                    }
                }
                _ => {
                    self.mouth.back(token);
                    break;
                }
            }
        }
        let value = digits.parse::<f64>().unwrap_or(0.0);
        value * self.unit()
    }

    /// Единица после числа. Без неё это просто число.
    fn unit(&mut self) -> f64 {
        let mut read = Vec::new();
        while let Some(token) = self.next() {
            let is_part = match &token.kind {
                Kind::Space => read.is_empty(),
                Kind::Char(one) => one.is_ascii_alphabetic(),
                Kind::Command(name) => {
                    if let Some(value) = self
                        .length(name)
                        .filter(|_| source(&read).trim().is_empty())
                    {
                        return value;
                    }
                    false
                }
                _ => false,
            };
            if !is_part {
                self.mouth.back(token);
                break;
            }
            read.push(token);
            let word = source(&read);
            let word = word.trim();
            if word == "true" {
                read.clear();
                continue;
            }
            if word.len() == 2 {
                if let Some(unit) = self.unit_of(word) {
                    self.stretch();
                    return unit;
                }
                break;
            }
        }
        // Пробел после числа только отделяет его от текста.
        if read.first().is_some_and(|own| own.kind == Kind::Space) {
            read.remove(0);
        }
        self.mouth.push(read);
        1.0
    }

    fn unit_of(&self, name: &str) -> Option<f64> {
        Some(match name {
            "pt" => 1.0,
            "bp" => 72.27 / 72.0,
            "in" => 72.27,
            "cm" => 72.27 / 2.54,
            "mm" => 7.227 / 2.54,
            "pc" => 12.0,
            "dd" => 1238.0 / 1157.0,
            "cc" => 14856.0 / 1157.0,
            "sp" => 1.0 / 65_536.0,
            "px" => 72.27 / 96.0,
            "em" => self.em(),
            "ex" => self.em() * 0.43,
            "mu" => self.em() / 18.0,
            _ => return None,
        })
    }

    /// Пропускает растяжимость: `plus 2pt minus 1pt`.
    fn stretch(&mut self) {
        for word in ["plus", "minus"] {
            let mut read = Vec::new();
            while let Some(token) = self.next() {
                let fits = match &token.kind {
                    Kind::Space => read.is_empty(),
                    Kind::Char(one) => {
                        let at = source(&read).trim().len();
                        word[at..].starts_with(*one)
                    }
                    _ => false,
                };
                if !fits {
                    self.mouth.back(token);
                    break;
                }
                read.push(token);
                if source(&read).trim() == word {
                    break;
                }
            }
            if source(&read).trim() != word {
                self.mouth.push(read);
                continue;
            }
            // Число с единицей или бесконечная растяжимость `1fil`.
            let is_amount = |kind: &Kind| match kind {
                Kind::Char(one) => one.is_ascii_digit() || matches!(one, '.' | ' '),
                Kind::Space => true,
                _ => false,
            };
            while let Some(token) = self.next() {
                if !is_amount(&token.kind) {
                    self.mouth.back(token);
                    break;
                }
            }
            let mut unit = 0;
            while let Some(token) = self.next() {
                let is_letter = match &token.kind {
                    Kind::Char('l') => unit > 1,
                    Kind::Char(one) => unit < 2 && one.is_ascii_alphabetic(),
                    Kind::Command(name) => unit == 0 && self.length(name).is_some(),
                    _ => false,
                };
                if !is_letter {
                    self.mouth.back(token);
                    break;
                }
                unit += 1;
            }
        }
    }
}

fn factor(digits: &str) -> f64 {
    match digits {
        "" => 1.0,
        "-" => -1.0,
        digits => digits.parse().unwrap_or(1.0),
    }
}
