//! Разбор на знаки RTF: скобки, управляющие слова и текст.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Token<'a> {
    Open,
    Close,
    /// Слово и число после него.
    Word(&'a str, Option<i32>),
    /// Знак после обратной черты: `~`, `*`, `-`.
    Symbol(u8),
    /// Байт в кодировке шрифта из записи `\'hh`.
    Byte(u8),
    Text(&'a [u8]),
    Binary(&'a [u8]),
}

pub(crate) struct Tokens<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Tokens<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, at: 0 }
    }

    fn while_true(&mut self, test: impl Fn(u8) -> bool) -> &'a [u8] {
        let rest = &self.bytes[self.at..];
        let len = rest.iter().position(|byte| !test(*byte));
        let taken = &rest[..len.unwrap_or(rest.len())];
        self.at += taken.len();
        taken
    }

    fn control(&mut self) -> Option<Token<'a>> {
        let first = *self.bytes.get(self.at)?;
        if !first.is_ascii_alphabetic() {
            self.at += 1;
            return Some(match first {
                b'\'' => {
                    let digits = self.bytes.get(self.at..self.at + 2).unwrap_or_default();
                    let value = std::str::from_utf8(digits).ok();
                    let value = value.and_then(|text| u8::from_str_radix(text, 16).ok());
                    if value.is_some() {
                        self.at += 2;
                    }
                    value.map_or(Token::Text(&[]), Token::Byte)
                }
                // Перевод строки после черты — конец абзаца.
                b'\r' | b'\n' => Token::Word("par", None),
                other => Token::Symbol(other),
            });
        }
        let word = self.while_true(|byte| byte.is_ascii_alphabetic());
        let word = std::str::from_utf8(word).unwrap_or_default();
        let is_negative = self.bytes.get(self.at) == Some(&b'-')
            && self.bytes.get(self.at + 1).is_some_and(u8::is_ascii_digit);
        self.at += usize::from(is_negative);
        let digits = self.while_true(|byte| byte.is_ascii_digit());
        let value = digits.iter().fold(0_i32, |value, digit| {
            let value = value.saturating_mul(10);
            value.saturating_add(i32::from(digit - b'0'))
        });
        let value = if is_negative { -value } else { value };
        let value = (!digits.is_empty()).then_some(value);
        // Один пробел после слова — разделитель, а не текст.
        self.at += usize::from(self.bytes.get(self.at) == Some(&b' '));
        if word == "bin" {
            let len = usize::try_from(value.unwrap_or_default()).unwrap_or_default();
            let end = self.at.saturating_add(len).min(self.bytes.len());
            let data = &self.bytes[self.at..end];
            self.at = end;
            return Some(Token::Binary(data));
        }
        Some(Token::Word(word, value))
    }
}

impl<'a> Iterator for Tokens<'a> {
    type Item = Token<'a>;

    fn next(&mut self) -> Option<Token<'a>> {
        // Переводы строк в файле ничего не значат.
        self.while_true(|byte| matches!(byte, b'\r' | b'\n' | 0));
        match self.bytes.get(self.at)? {
            b'{' => {
                self.at += 1;
                Some(Token::Open)
            }
            b'}' => {
                self.at += 1;
                Some(Token::Close)
            }
            b'\\' => {
                self.at += 1;
                self.control()
            }
            _ => Some(Token::Text(self.while_true(|byte| {
                !matches!(byte, b'{' | b'}' | b'\\' | b'\r' | b'\n' | 0)
            }))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_bytes_and_text_are_split() {
        let tokens: Vec<_> = Tokens::new(b"{\\b0 a \\'e0\\u-10?\\bin3 }{\\\\*\\~}\r\nz").collect();
        let expected = [
            Token::Open,
            Token::Word("b", Some(0)),
            Token::Text(b"a "),
            Token::Byte(0xE0),
            Token::Word("u", Some(-10)),
            Token::Text(b"?"),
            Token::Binary(b"}{\\"),
            Token::Symbol(b'*'),
            Token::Symbol(b'~'),
            Token::Close,
            Token::Text(b"z"),
        ];
        assert_eq!(tokens, expected);
    }
}
