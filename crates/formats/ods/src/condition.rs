//! Условия OpenDocument: `cell-content()>=5`, `between(1,5)`.

use ro_sheets::Comparison;

const SIGNS: [(&str, Comparison); 7] = [
    ("<=", Comparison::LessOrEqual),
    (">=", Comparison::GreaterOrEqual),
    ("!=", Comparison::NotEqual),
    ("<>", Comparison::NotEqual),
    ("<", Comparison::Less),
    (">", Comparison::Greater),
    ("=", Comparison::Equal),
];

/// Знак сравнения для записи. У промежутков его нет.
pub(crate) fn sign(comparison: Comparison) -> Option<&'static str> {
    let known = SIGNS.iter().find(|(_, own)| *own == comparison);
    known.map(|(sign, _)| *sign)
}

/// Знак в начале текста и всё, что после него.
pub(crate) fn compared(text: &str) -> Option<(Comparison, &str)> {
    let text = text.trim();
    let mut signs = SIGNS.iter();
    signs.find_map(|(sign, own)| Some((*own, text.strip_prefix(sign)?.trim())))
}

/// Аргументы записи `name(…)`. `None` — это другая запись.
pub(crate) fn arguments<'a>(text: &'a str, name: &str) -> Option<Vec<&'a str>> {
    let inner = text.trim().strip_prefix(name)?.trim_start();
    let inner = inner.strip_prefix('(')?.strip_suffix(')')?;
    let (mut depth, mut is_quoted, mut start) = (0_u32, false, 0);
    let mut output = Vec::new();
    for (at, symbol) in inner.char_indices() {
        match symbol {
            '"' => is_quoted = !is_quoted,
            _ if is_quoted => {}
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth = depth.checked_sub(1)?,
            ',' if depth == 0 => {
                output.push(inner[start..at].trim());
                start = at + 1;
            }
            _ => {}
        }
    }
    output.push(inner[start..].trim());
    Some(output)
}

/// Строки в кавычках через точку с запятой: `"да";"нет"`.
pub(crate) fn strings(text: &str) -> Option<Vec<String>> {
    let mut output = Vec::new();
    let mut symbols = text.trim().chars().peekable();
    loop {
        let mut word = String::new();
        if symbols.next()? != '"' {
            return None;
        }
        loop {
            match symbols.next()? {
                '"' if symbols.next_if_eq(&'"').is_some() => word.push('"'),
                '"' => break,
                symbol => word.push(symbol),
            }
        }
        output.push(word);
        while symbols.next_if(|symbol| symbol.is_whitespace()).is_some() {}
        match symbols.next() {
            None => return Some(output),
            Some(';') => {}
            Some(_) => return None,
        }
        while symbols.next_if(|symbol| symbol.is_whitespace()).is_some() {}
    }
}

/// Текст в кавычках для записи.
pub(crate) fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('"', "\"\""))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conditions_are_split() {
        assert_eq!(compared(" >= 5"), Some((Comparison::GreaterOrEqual, "5")));
        assert_eq!(compared("5"), None);
        assert_eq!(
            arguments("between(MAX([.A1];2),\"a,b\")", "between"),
            Some(vec!["MAX([.A1];2)", "\"a,b\""])
        );
        assert_eq!(arguments("not-between(1,2)", "between"), None);
        assert_eq!(
            strings("\"да\"; \"не\"\"т\""),
            Some(vec!["да".to_owned(), "не\"т".to_owned()])
        );
        assert_eq!(strings("[.A1:.A5]"), None);
    }
}
