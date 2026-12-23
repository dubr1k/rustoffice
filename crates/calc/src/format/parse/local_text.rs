//! Маска ТЕКСТ записана на языке Excel. У формата ячейки в XLSX своя,
//! независимая от интерфейса запись, поэтому проверки разделены.

use super::{
    Calendar, FormatCode, Language, Parser, Section, Token, Unit, resolve_minutes, split_sections,
};
use crate::TextPlatform;

impl FormatCode {
    pub(crate) fn for_text(code: &str, language: Language, platform: TextPlatform) -> Option<Self> {
        if !platform.russian_mac(language) {
            return Some(Self::parse(code, language));
        }

        let parts = split_sections(code);
        if parts.len() > 4 {
            return None;
        }
        let mut sections = parts
            .into_iter()
            .map(|text| Parser::new(text, language).russian_mac_section())
            .collect::<Option<Vec<_>>>()?;
        if let Some(at) = sections
            .iter()
            .position(|s| s.tokens.contains(&Token::Text))
        {
            let text = &sections[at];
            if at + 1 != sections.len()
                || text.condition.is_some()
                || !text.tokens.iter().all(|token| {
                    matches!(
                        token,
                        Token::Text | Token::Literal(_) | Token::Skip(_) | Token::Fill(_)
                    )
                })
            {
                return None;
            }
            // Одна текстовая маска не меняет число. Excel использует
            // общий формат, даже если у @ есть подпись или код B2.
            if at == 0 {
                sections.insert(
                    0,
                    Section {
                        tokens: vec![Token::General],
                        ..Section::default()
                    },
                );
            }
        }
        Some(Self { sections })
    }
}

/// Строчная «м» всегда обозначает минуты. Прописная «М» обозначает
/// месяц, а рядом с часами и секундами уточняется в resolve_minutes.
fn date_unit(symbol: char) -> Option<Unit> {
    Some(match symbol {
        'г' | 'Г' => Unit::Year,
        'b' | 'B' => Unit::BuddhistYear,
        'g' | 'G' => Unit::Era,
        'М' => Unit::Month,
        'д' | 'Д' => Unit::Day,
        'ч' | 'Ч' => Unit::Hour,
        'м' => Unit::Minute,
        'с' | 'С' => Unit::Second,
        _ => return None,
    })
}

impl Parser {
    fn russian_mac_section(mut self) -> Option<Section> {
        self.section.mac_mask = true;
        let mut date_separator = false;
        while let Some(&symbol) = self.symbols.get(self.at) {
            // step поглощает кавычки, экранирование и скобки целиком.
            // Разделители в этих фрагментах не влияют на разбор числа.
            let next = self.symbols.get(self.at + 1);
            match symbol {
                '.' | ':' => {
                    date_separator = true;
                    if next == Some(&symbol) {
                        self.at += 1;
                        continue;
                    }
                }
                '0' | '#' | '?' if date_separator => return None,
                '[' if !self.valid_mac_bracket() => return None,
                '/' if !self.section.is_date() && !self.starts_fraction() => return None,
                ',' if self.section.is_date() && next == Some(&'0') => {
                    self.subseconds()?;
                    continue;
                }
                'G' | 'g' if self.rest_starts("General") => return None,
                'S' | 's' if self.rest_starts("Standard") => return None,
                'B' | 'b' if next.is_some_and(char::is_ascii_digit) => {
                    if !self.section.tokens.is_empty() {
                        return None;
                    }
                    let requested = match next {
                        Some('1') => Calendar::Gregorian,
                        Some('2') => Calendar::Hijri,
                        _ => return None,
                    };
                    if let Some(active) = self.section.calendar {
                        if active != requested || self.section.locale.is_some() {
                            return None;
                        }
                    } else if self.section.locale.is_none() {
                        // Язык перед B2 уже выбрал календарь. Если язык
                        // следует за B2, меняются только названия.
                        self.section.calendar = Some(requested);
                    }
                    self.at += 2;
                    continue;
                }
                'B' if next.is_none() => return None,
                'E' if !self.has_digits() || !matches!(next, Some('+' | '-')) => return None,
                'e' => {
                    while self.symbols.get(self.at) == Some(&'e') {
                        self.at += 1;
                    }
                    self.section.tokens.push(Token::Date(Unit::Year, 4));
                    continue;
                }
                ' ' | '\u{a0}'
                    if matches!(
                        self.section.tokens.last(),
                        Some(Token::Digit(_) | Token::Group)
                    ) =>
                {
                    // После последней цифры пробел уменьшает число в тысячу раз.
                    // Исключение — пробел перед системным знаком рубля.
                    self.at += 1;
                    if next == Some(&'₽') {
                        self.literal(' ');
                    } else {
                        self.section.tokens.push(Token::Group);
                    }
                    continue;
                }
                _ => {}
            }
            self.step(symbol, date_unit);
        }

        if (self.section.is_date() || self.section.calendar.is_some()) && self.has_digits() {
            return None;
        }
        resolve_minutes(&mut self.section.tokens);
        Some(self.section)
    }

    fn subseconds(&mut self) -> Option<()> {
        self.at += 1;
        let start = self.at;
        while self.symbols.get(self.at) == Some(&'0') {
            self.at += 1;
        }
        let places = self.at - start;
        if places > 3 {
            return None;
        }
        self.section.tokens.push(Token::Fraction(places));
        Some(())
    }

    fn starts_fraction(&self) -> bool {
        let tokens = &self.section.tokens;
        // Числитель смешанной дроби отделяют экранированным пробелом.
        let before = tokens.iter().rev().find(|t| !matches!(t, Token::Digit(_)));
        matches!(tokens.last(), Some(Token::Digit(_)))
            && matches!(self.symbols.get(self.at + 1), Some('0' | '#' | '?'))
            && !matches!(before, Some(Token::Group))
            && !tokens.contains(&Token::Point)
            && !tokens.contains(&Token::Slash)
    }

    fn valid_mac_bracket(&self) -> bool {
        let rest = &self.symbols[self.at + 1..];
        let Some(end) = rest.iter().position(|c| *c == ']') else {
            return false;
        };
        let body = &rest[..end];
        match body.first() {
            Some('$' | '=' | '<' | '>') => true,
            Some('ч' | 'Ч' | 'м' | 'М' | 'с' | 'С')
                if body
                    .iter()
                    .all(|c| super::unit_of(*c) == super::unit_of(body[0])) =>
            {
                true
            }
            Some(c) if c.is_ascii() => false,
            _ => super::parse_color(&body.iter().collect::<String>()).is_some(),
        }
    }
}
