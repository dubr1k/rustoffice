//! Границы значений внутри словаря и массива.

/// Предел вложенности скобок при пропуске значения.
const MAX_DEPTH: usize = 128;

/// Записи словаря в исходном порядке: имя без косой черты и байты значения.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Entries(Vec<(Vec<u8>, Vec<u8>)>);

impl Entries {
    /// Разбирает словарь с окружающими `<<` и `>>`.
    pub fn parse(data: &[u8]) -> Option<Self> {
        let mut at = skip_space(data, 0);
        at = data.get(at..)?.starts_with(b"<<").then_some(at + 2)?;
        let mut entries = Vec::new();
        loop {
            at = skip_space(data, at);
            if data.get(at..)?.starts_with(b">>") {
                return Some(Self(entries));
            }
            if data.get(at) != Some(&b'/') {
                return None;
            }
            let end = token_end(data, at + 1);
            let key = data[at + 1..end].to_vec();
            let start = skip_space(data, end);
            at = value_end(data, start)?;
            entries.push((key, data[start..at].to_vec()));
        }
    }

    pub fn get(&self, key: &str) -> Option<&[u8]> {
        let found = self.0.iter().find(|(known, _)| known == key.as_bytes());
        found.map(|(_, value)| value.as_slice())
    }

    pub fn set(&mut self, key: &str, value: impl Into<Vec<u8>>) {
        let value = value.into();
        match self.0.iter_mut().find(|(known, _)| known == key.as_bytes()) {
            Some((_, slot)) => *slot = value,
            None => self.0.push((key.as_bytes().to_vec(), value)),
        }
    }

    pub fn remove(&mut self, key: &str) {
        self.0.retain(|(known, _)| known != key.as_bytes());
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut output = b"<<".to_vec();
        for (key, value) in &self.0 {
            output.push(b'/');
            output.extend_from_slice(key);
            output.push(b' ');
            output.extend_from_slice(value);
            output.push(b'\n');
        }
        output.extend_from_slice(b">>");
        output
    }
}

/// Элементы массива с окружающими скобками.
pub(crate) fn elements(data: &[u8]) -> Option<Vec<Vec<u8>>> {
    let mut at = skip_space(data, 0);
    at = (data.get(at) == Some(&b'[')).then_some(at + 1)?;
    let mut output = Vec::new();
    loop {
        at = skip_space(data, at);
        if *data.get(at)? == b']' {
            return Some(output);
        }
        let end = value_end(data, at)?;
        output.push(data[at..end].to_vec());
        at = end;
    }
}

fn is_space(byte: u8) -> bool {
    matches!(byte, 0 | 9 | 10 | 12 | 13 | 32)
}

fn is_delimiter(byte: u8) -> bool {
    matches!(
        byte,
        b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%'
    )
}

/// Пропускает пробелы и комментарии.
pub(super) fn skip_space(data: &[u8], mut at: usize) -> usize {
    while let Some(byte) = data.get(at) {
        if *byte == b'%' {
            while data.get(at).is_some_and(|byte| !matches!(byte, 10 | 13)) {
                at += 1;
            }
        } else if is_space(*byte) {
            at += 1;
        } else {
            break;
        }
    }
    at
}

pub(super) fn token_end(data: &[u8], mut at: usize) -> usize {
    while data
        .get(at)
        .is_some_and(|byte| !is_space(*byte) && !is_delimiter(*byte))
    {
        at += 1;
    }
    at
}

fn integer_end(data: &[u8], at: usize) -> Option<usize> {
    let end = token_end(data, at);
    (end > at && data[at..end].iter().all(u8::is_ascii_digit)).then_some(end)
}

/// Конец ссылки вида `12 0 R`.
pub(super) fn reference_end(data: &[u8], at: usize) -> Option<usize> {
    let second = skip_space(data, integer_end(data, at)?);
    let third = skip_space(data, integer_end(data, second)?);
    let end = token_end(data, third);
    (&data[third..end] == b"R").then_some(end)
}

pub(super) fn string_end(data: &[u8], mut at: usize) -> Option<usize> {
    let mut depth = 0_usize;
    loop {
        match *data.get(at)? {
            b'\\' => at += 1,
            b'(' => depth += 1,
            b')' => depth -= 1,
            _ => {}
        }
        at += 1;
        if depth == 0 {
            return Some(at);
        }
    }
}

pub(super) fn value_end(data: &[u8], at: usize) -> Option<usize> {
    let mut closing: Vec<&[u8]> = Vec::new();
    let mut at = at;
    loop {
        at = skip_space(data, at);
        let rest = data.get(at..)?;
        if closing.last().is_some_and(|mark| rest.starts_with(mark)) {
            at += closing.pop().map_or(0, <[u8]>::len);
        } else if rest.starts_with(b"<<") {
            closing.push(b">>");
            at += 2;
        } else {
            match *rest.first()? {
                b'[' => {
                    closing.push(b"]");
                    at += 1;
                }
                b'(' => at = string_end(data, at)?,
                b'<' => at += rest.iter().position(|byte| *byte == b'>')? + 1,
                b'/' => at = token_end(data, at + 1),
                _ => {
                    let end = reference_end(data, at).unwrap_or_else(|| token_end(data, at));
                    at = (end > at).then_some(end)?;
                }
            }
        }
        if closing.is_empty() {
            return Some(at);
        }
        if closing.len() > MAX_DEPTH {
            return None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_raw_values() {
        let source = b"<</A 1/B 12 0 R % note\n/C[/X(a\\)(b))<</D<0a>>>]/E true/F(x)>>";
        let mut entries = Entries::parse(source).unwrap();
        assert_eq!(entries.get("B"), Some(&b"12 0 R"[..]));
        assert_eq!(entries.get("C"), Some(&b"[/X(a\\)(b))<</D<0a>>>]"[..]));
        let list = elements(entries.get("C").unwrap()).unwrap();
        assert_eq!(list, [&b"/X"[..], b"(a\\)(b))", b"<</D<0a>>>"]);
        entries.set("A", "2");
        entries.remove("E");
        let again = Entries::parse(&entries.to_bytes()).unwrap();
        assert_eq!((again.get("A"), again.get("E")), (Some(&b"2"[..]), None));
        assert_eq!(elements(b"[1 0 R 2 3 0 R]").unwrap().len(), 3);
    }

    #[test]
    fn rejects_truncated_input() {
        let source = b"<</A[1 2(x)]/B<</C<00>>>>>";
        for end in 0..source.len() {
            assert_eq!(Entries::parse(&source[..end]), None, "{end}");
        }
        assert_eq!(elements(&b"[".repeat(1000)), None);
    }
}
