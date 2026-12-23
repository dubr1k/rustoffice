//! Списки литературы в файлах BIB.

use std::collections::HashMap;
use std::ops::Range;

use crate::{Problem, ProblemKind};

/// Запись списка: статья, книга или другой источник.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Вид источника строчными буквами: `article`, `book`.
    pub kind: String,
    pub key: String,
    /// Поля по порядку, имена строчными буквами. В значениях остаётся разметка.
    pub fields: Vec<(String, String)>,
    /// Место ключа в исходнике.
    pub place: Range<usize>,
}

impl Entry {
    pub fn field(&self, name: &str) -> Option<&str> {
        let mut fields = self.fields.iter();
        let found = fields.find(|(own, value)| own == name && !value.trim().is_empty());
        found.map(|(_, value)| value.as_str())
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Bibliography {
    pub entries: Vec<Entry>,
    pub problems: Vec<Problem>,
}

/// Похоже ли начало файла на список литературы.
pub fn is_bibliography(text: &str) -> bool {
    let mut lines = text.lines().map(str::trim_start);
    let first = lines.find(|line| !line.is_empty() && !line.starts_with('%'));
    let Some(rest) = first.and_then(|line| line.trim_start_matches('\u{FEFF}').strip_prefix('@'))
    else {
        return false;
    };
    let name = rest.trim_start_matches(|one: char| one.is_ascii_alphabetic());
    name.len() < rest.len() && name.trim_start().starts_with(['{', '('])
}

/// Больше записей из одного файла не читается.
const MOST: usize = 50_000;

pub fn read(text: &str) -> Bibliography {
    let mut reader = Reader {
        text,
        at: 0,
        strings: HashMap::new(),
    };
    let mut output = Bibliography::default();
    // Всё, что вне записей, — примечания.
    while let Some(found) = text[reader.at..].find('@') {
        if output.entries.len() >= MOST {
            break;
        }
        let start = reader.at + found;
        reader.at = start + 1;
        match reader.entry() {
            Read::Entry(entry) => output.entries.push(entry),
            Read::Other => {}
            Read::Broken(key) => {
                output.problems.push(Problem {
                    kind: ProblemKind::BrokenEntry(key),
                    range: start..start + 1,
                });
                // Следующая запись начинается с новой строки.
                let next = text[start + 1..].find("\n@");
                reader.at = next.map_or(text.len(), |next| start + 1 + next);
            }
        }
    }
    output
}

enum Read {
    Entry(Entry),
    /// Строка-сокращение, примечание или знак `@` в тексте.
    Other,
    Broken(String),
}

struct Reader<'a> {
    text: &'a str,
    at: usize,
    /// Сокращения из `@string`.
    strings: HashMap<String, String>,
}

impl<'a> Reader<'a> {
    fn rest(&self) -> &'a str {
        &self.text[self.at..]
    }

    fn blank(&mut self) {
        let rest = self.rest();
        self.at += rest.len() - rest.trim_start().len();
    }

    fn take(&mut self, symbol: char) -> bool {
        self.blank();
        let found = self.rest().starts_with(symbol);
        self.at += usize::from(found) * symbol.len_utf8();
        found
    }

    fn word(&mut self, fits: impl Fn(char) -> bool) -> &'a str {
        self.blank();
        let rest = self.rest();
        let end = rest.find(|one: char| !fits(one)).unwrap_or(rest.len());
        self.at += end;
        &rest[..end]
    }

    fn entry(&mut self) -> Read {
        let kind = self.word(|one| one.is_ascii_alphabetic()).to_lowercase();
        let close = if self.take('{') {
            '}'
        } else if self.take('(') {
            ')'
        } else {
            return Read::Other;
        };
        match kind.as_str() {
            "" => return Read::Other,
            "comment" | "preamble" => {
                return match self.braced(close) {
                    Some(_) => Read::Other,
                    None => Read::Broken(kind),
                };
            }
            "string" => {
                return match self.field(close) {
                    Some((name, value)) => {
                        self.strings.insert(name, value);
                        self.blank();
                        self.take(close);
                        Read::Other
                    }
                    None => Read::Broken(kind),
                };
            }
            _ => {}
        }
        self.blank();
        let start = self.at;
        let key = self.word(|one| one != ',' && one != close && one != '\n');
        let key = key.trim_end().to_owned();
        let place = start..start + key.len();
        let mut fields = Vec::new();
        loop {
            if self.take(close) {
                break;
            }
            if self.take(',') {
                continue;
            }
            match self.field(close) {
                Some(field) => fields.push(field),
                None => return Read::Broken(key),
            }
        }
        Read::Entry(Entry {
            kind,
            key,
            fields,
            place,
        })
    }

    /// `имя = значение`. `None` — запись оборвана.
    fn field(&mut self, close: char) -> Option<(String, String)> {
        let name = self.word(|one| !one.is_whitespace() && !"={},()\"#".contains(one));
        let name = name.to_lowercase();
        if name.is_empty() || !self.take('=') {
            return None;
        }
        let mut value = String::new();
        loop {
            self.blank();
            if self.take('{') {
                value.push_str(self.braced('}')?);
            } else if self.take('"') {
                value.push_str(self.quoted()?);
            } else {
                let word = self.word(|one| {
                    !one.is_whitespace() && !matches!(one, ',' | '#' | '"' | '{') && one != close
                });
                if word.is_empty() {
                    return None;
                }
                let known = self.strings.get(&word.to_lowercase());
                value.push_str(known.map_or(word, String::as_str));
            }
            if !self.take('#') {
                break;
            }
        }
        Some((name, value))
    }

    /// Текст до парной скобки. Сама скобка пройдена.
    fn braced(&mut self, close: char) -> Option<&'a str> {
        let rest = self.rest();
        let mut depth = 0_usize;
        for (at, symbol) in rest.char_indices() {
            if depth == 0 && symbol == close {
                self.at += at + 1;
                return Some(&rest[..at]);
            }
            match symbol {
                '{' => depth += 1,
                '}' => depth = depth.saturating_sub(1),
                _ => {}
            }
        }
        None
    }

    fn quoted(&mut self) -> Option<&'a str> {
        let rest = self.rest();
        let mut depth = 0_usize;
        for (at, symbol) in rest.char_indices() {
            match symbol {
                '"' if depth == 0 => {
                    self.at += at + 1;
                    return Some(&rest[..at]);
                }
                '{' => depth += 1,
                '}' => depth = depth.saturating_sub(1),
                _ => {}
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_are_read() {
        let text = "Примечание\n@string{nauka = \"Наука\"}\n\
                    @Book{ivanov2020,\n  author = {Иванов, И. {\\'E}},\n  title = \"Книга {\"}о\",\n\
                    publisher = nauka # { М.}, year = 2020,\n}\n@comment{x}\n@article(b, year=1)";
        let read = read(text);
        assert!(read.problems.is_empty(), "{:?}", read.problems);
        assert_eq!(read.entries.len(), 2);
        let book = &read.entries[0];
        assert_eq!(
            (book.kind.as_str(), book.key.as_str()),
            ("book", "ivanov2020")
        );
        assert_eq!(&text[book.place.clone()], "ivanov2020");
        assert_eq!(book.field("publisher"), Some("Наука М."));
        assert_eq!(book.field("title"), Some("Книга {\"}о"));
        assert_eq!(book.field("year"), Some("2020"));
    }

    #[test]
    fn broken_entry_does_not_hide_the_next() {
        let read = read("@book{a, title = {x\n@book{b, year = 1}");
        assert_eq!(read.problems.len(), 1);
        assert_eq!(read.entries.last().unwrap().key, "b");
        assert!(is_bibliography("% список\n@book{a}"));
        assert!(!is_bibliography("почта a@b.ru"));
    }
}
