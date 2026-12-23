//! Записи PCRE2, которые `fancy-regex` понимает только в виде Oniguruma:
//! рекурсия `(?R)`, `(?1)`, `(?&имя)` и обратные ссылки `\g{1}`.

/// Та же группа в записи `<1>` или `<имя>`.
fn target(text: &str) -> Option<&str> {
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    let is_number = !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit());
    let is_name = text.starts_with(|c: char| c.is_alphabetic() || c == '_')
        && text.chars().all(|c| c.is_alphanumeric() || c == '_');
    (is_number || is_name).then_some(text)
}

/// Вызов группы в начале `rest` и его длина.
fn call(rest: &str) -> Option<(String, usize)> {
    let body = rest.strip_prefix("(?")?;
    let (inner, _) = body.split_once(')')?;
    let length = inner.len() + 3;
    if inner == "R" {
        return Some((r"\g<0>".to_owned(), length));
    }
    let name = match inner.strip_prefix('&') {
        Some(name) => target(name)?,
        // Буквы без знака & — это флаги: `(?i)`.
        None => target(inner).filter(|text| text.ends_with(|c: char| c.is_ascii_digit()))?,
    };
    let is_flags =
        !inner.starts_with(['&', '+', '-']) && !name.starts_with(|c: char| c.is_ascii_digit());
    (!is_flags).then(|| (format!(r"\g<{name}>"), length))
}

/// Обратная ссылка `\g1`, `\g-1`, `\g{1}` или `\g{имя}`.
fn back_reference(rest: &str) -> Option<(String, usize)> {
    let body = rest.strip_prefix(r"\g")?;
    let (name, length) = match body.strip_prefix('{') {
        Some(inner) => {
            let (inner, _) = inner.split_once('}')?;
            (inner, inner.len() + 4)
        }
        None => {
            let sign = usize::from(body.starts_with(['+', '-']));
            let digits = body[sign..].find(|c: char| !c.is_ascii_digit());
            let end = sign + digits.unwrap_or(body.len() - sign);
            (&body[..end], end + 2)
        }
    };
    Some((format!(r"\k<{}>", target(name)?), length))
}

pub(super) fn translate(pattern: &str) -> String {
    let mut output = String::with_capacity(pattern.len());
    let mut rest = pattern;
    let mut is_class = false;
    while let Some(symbol) = rest.chars().next() {
        let found = match symbol {
            '(' if !is_class => call(rest),
            '\\' if !is_class => back_reference(rest),
            _ => None,
        };
        if let Some((text, length)) = found {
            output.push_str(&text);
            rest = &rest[length..];
            continue;
        }
        let mut length = symbol.len_utf8();
        match symbol {
            // Дословный участок и экранированный знак не разбираются.
            '\\' if rest.starts_with(r"\Q") => {
                length = rest.find(r"\E").map_or(rest.len(), |end| end + 2);
            }
            '\\' => length += rest[1..].chars().next().map_or(0, char::len_utf8),
            '[' if !is_class => {
                is_class = true;
                // Скобка сразу после начала набора — обычный знак.
                let body = rest[1..].strip_prefix('^').unwrap_or(&rest[1..]);
                length = rest.len() - body.len() + usize::from(body.starts_with(']'));
            }
            '[' if rest.starts_with("[:") => {
                length = rest.find(":]").map_or(1, |end| end + 2);
            }
            ']' => is_class = false,
            _ => {}
        }
        output.push_str(&rest[..length]);
        rest = &rest[length..];
    }
    output
}

#[cfg(test)]
mod tests {
    use super::translate;

    #[test]
    fn calls_and_references_are_rewritten() {
        for (from, to) in [
            (r"\((?:[^()]|(?R))*\)", r"\((?:[^()]|\g<0>)*\)"),
            (r"(a)(?1)(?-1)(?+1)(b)", r"(a)\g<1>\g<-1>\g<+1>(b)"),
            (r"(?<n>\d)(?&n)", r"(?<n>\d)\g<n>"),
            (r"(a)\g1\g{-1}\g{1}", r"(a)\k<1>\k<-1>\k<1>"),
            (r"(?i)a(?-i)b(?s-m)", r"(?i)a(?-i)b(?s-m)"),
            (r"\(?R\)[(?R)][]()]\Q(?R)\E", r"\(?R\)[(?R)][]()]\Q(?R)\E"),
            (r"(?<=я)(?:б)(?P>n)", r"(?<=я)(?:б)(?P>n)"),
        ] {
            assert_eq!(translate(from), to);
        }
    }
}
