//! Разметка исходника для подсветки и проверки. Состояние хранит только
//! переходы между строками. Все смещения в байтах UTF-8.
use crate::CodeLanguage as Lang;
use std::ops::Range;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Code,
    Comment,
    String,
}

/// Состояние перед первым байтом строки. Одиночные кавычки переносятся
/// через перевод строки только при экранировании.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Default)]
pub enum State {
    #[default]
    Plain,
    Block(usize),
    String(&'static str),
    /// Литерал Rust без экранирования. Конец — кавычка и до 255 решёток.
    Raw(&'static str),
}

fn raw_start(text: &str, pos: usize) -> Option<(usize, &'static str)> {
    let rest = &text[pos..];
    let prefix = if rest.starts_with('r') {
        1
    } else if rest.starts_with("br") || rest.starts_with("cr") {
        2
    } else {
        return None;
    };
    let tail = &rest[prefix..];
    let hashes = tail.bytes().take(256).take_while(|b| *b == b'#').count();
    if hashes > 255
        || !tail[hashes..].starts_with('"')
        || text[..pos].ends_with(|c: char| c == '_' || c.is_alphanumeric())
    {
        return None;
    }
    const END: [u8; 256] = {
        let mut bytes = [b'#'; 256];
        bytes[0] = b'"';
        bytes
    };
    Some((prefix + hashes + 1, str::from_utf8(&END[..=hashes]).ok()?))
}

fn raw(rest: &str, from: usize, end: &'static str, state: &mut State) -> usize {
    if let Some(i) = rest[from..].find(end) {
        *state = State::Plain;
        from + i + end.len()
    } else {
        *state = State::Raw(end);
        rest.len()
    }
}

fn quoted(rest: &str, skip: usize, delimiter: &'static str, state: &mut State) -> usize {
    let mut escaped = false;
    for (i, c) in rest.char_indices().skip(skip) {
        if escaped {
            escaped = false;
            continue;
        }
        if c == '\\' {
            escaped = true;
            continue;
        }
        if rest[i..].starts_with(delimiter) {
            *state = State::Plain;
            return i + delimiter.len();
        }
    }
    *state = if escaped || delimiter.len() == 3 || delimiter == "`" {
        State::String(delimiter)
    } else {
        State::Plain
    };
    rest.len()
}

fn comment(rest: &str, from: usize, mut depth: usize, nested: bool, state: &mut State) -> usize {
    let bytes = rest.as_bytes();
    let mut pos = from;
    while pos + 1 < bytes.len() {
        match &bytes[pos..pos + 2] {
            b"*/" => {
                depth -= 1;
                pos += 2;
                if depth == 0 {
                    *state = State::Plain;
                    return pos;
                }
            }
            b"/*" if nested => {
                depth += 1;
                pos += 2;
            }
            _ => pos += 1,
        }
    }
    *state = State::Block(depth);
    rest.len()
}

/// Вне экрана нужно только состояние на входе в следующую строку.
/// В Rust его могут изменить блочный комментарий и литералы, включая
/// незаконченные. До первого разделителя достаточно сравнивать байты.
pub fn advance(text: &str, language: Lang, state: &mut State) {
    if language == Lang::Rust && *state == State::Plain {
        let bytes = text.as_bytes();
        if bytes.len() >= 128 {
            // На длинной строке стандартный поиск работает целыми блоками.
            if !bytes.contains(&b'/')
                && !bytes.contains(&b'"')
                && !bytes.contains(&b'\'')
                && !bytes.contains(&b'`')
            {
                return;
            }
        } else {
            let Some(first) = bytes
                .iter()
                .position(|b| matches!(b, b'/' | b'"' | b'\'' | b'`'))
            else {
                return;
            };
            if bytes[first..].starts_with(b"//") {
                return;
            }
        }
    }
    // Начало сырого литерала может стоять до первой кавычки.
    scan(text, language, state, |_, _| {});
}

/// Непересекающиеся участки одной строки без перевода строки.
pub fn scan(
    text: &str,
    language: Lang,
    state: &mut State,
    mut visit: impl FnMut(Range<usize>, Kind),
) {
    if language == Lang::Plain {
        return;
    }
    let hash = matches!(
        language,
        Lang::Python | Lang::Shell | Lang::Toml | Lang::Yaml
    );
    let slash = !hash && !matches!(language, Lang::Sql | Lang::Json);
    let nested = matches!(language, Lang::Rust | Lang::Swift | Lang::Kotlin);
    let mut pos = 0;
    let mut start = 0;
    while pos < text.len() {
        let rest = &text[pos..];
        let Some(c) = rest.chars().next() else { break };
        let (size, kind) = if let State::Block(depth) = *state {
            (comment(rest, 0, depth, nested, state), Kind::Comment)
        } else if let State::String(delimiter) = *state {
            (quoted(rest, 0, delimiter, state), Kind::String)
        } else if let State::Raw(end) = *state {
            (raw(rest, 0, end, state), Kind::String)
        } else if language == Lang::Rust
            && matches!(c, 'r' | 'b' | 'c')
            && let Some((from, end)) = raw_start(text, pos)
        {
            (raw(rest, from, end, state), Kind::String)
        } else if (hash
            && c == '#'
            && (language != Lang::Shell
                || pos == 0
                || text[..pos].ends_with(|c: char| {
                    c.is_whitespace() || matches!(c, ';' | '|' | '&' | '(' | ')')
                })))
            || (slash && rest.starts_with("//"))
            || (language == Lang::Sql && rest.starts_with("--"))
        {
            (rest.len(), Kind::Comment)
        } else if (slash || language == Lang::Sql) && rest.starts_with("/*") {
            (comment(rest, 2, 1, nested, state), Kind::Comment)
        } else if language == Lang::Rust
            && c == '\''
            && rest[1..].starts_with(|ch: char| ch.is_alphabetic() || ch == '_')
            && rest[1..].chars().nth(1) != Some('\'')
        {
            pos += 1;
            continue;
        } else if matches!(c, '\'' | '"' | '`') {
            let multi = matches!(
                language,
                Lang::Python | Lang::Swift | Lang::Kotlin | Lang::Toml
            );
            let delimiter = match c {
                '\'' if multi && rest.starts_with("'''") => "'''",
                '"' if multi && rest.starts_with("\"\"\"") => "\"\"\"",
                '\'' => "'",
                '"' => "\"",
                _ => "`",
            };
            (
                quoted(rest, delimiter.len(), delimiter, state),
                Kind::String,
            )
        } else {
            pos += c.len_utf8();
            continue;
        };
        if start < pos {
            visit(start..pos, Kind::Code);
        }
        visit(pos..pos + size, kind);
        pos += size;
        start = pos;
    }
    if start < pos {
        visit(start..pos, Kind::Code);
    }
}
