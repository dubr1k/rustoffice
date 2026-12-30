//! Контекст незаконченной формулы. Границы курсора в символах egui,
//! диапазоны замен в байтах UTF-8. Текст в кавычках не содержит ссылок.
use ro_calc::{
    Cell,
    catalog::{self, Entry},
};
use ro_i18n::Language;
use std::ops::Range;

pub(crate) fn byte(text: &str, cursor: usize) -> usize {
    text.char_indices()
        .nth(cursor)
        .map_or(text.len(), |(i, _)| i)
}
pub(crate) fn call(head: &str, l: Language) -> Option<(&'static Entry, usize)> {
    let mut stack = Vec::new();
    let mut quote = None;
    for (at, ch) in head.char_indices() {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' => quote = Some(ch),
            '(' | '{' | '[' => {
                let name = head[..at]
                    .trim_end()
                    .rsplit(|c: char| !c.is_alphanumeric() && !matches!(c, '.' | '_'))
                    .next()?
                    .to_uppercase();
                let e = (ch == '(')
                    .then(|| catalog::find(&name).or_else(|| catalog::by_russian_name(&name)))
                    .flatten();
                stack.push((e, 0));
            }
            ')' | '}' | ']' => {
                stack.pop();
            }
            c if c == l.pick(';', ',') => {
                if let Some((_, n)) = stack.last_mut() {
                    *n += 1;
                }
            }
            _ => {}
        }
    }
    stack.into_iter().rev().find_map(|(e, n)| Some((e?, n)))
}

pub(crate) fn cycle(text: &str, caret: usize) -> Option<(Range<usize>, String)> {
    if !text.starts_with('=') {
        return None;
    }
    let pos = byte(text, caret);
    let token = |c: char| c.is_ascii_alphanumeric() || matches!(c, '$' | ':');
    let start = text[..pos]
        .char_indices()
        .rev()
        .find(|&(_, c)| !token(c))
        .map(|(i, c)| i + c.len_utf8())?;
    let end = pos + text[pos..].find(|c| !token(c)).unwrap_or(text.len() - pos);
    let before = &text[..start];
    if before.matches('"').count() % 2 == 1
        || before.matches('\'').count() % 2 == 1
        || before.ends_with(['_', '[', '.'])
        || text[end..].starts_with(['(', '!', ']', '_', '.'])
    {
        return None;
    }
    let word = &text[start..end];
    let mut addresses = word.split(':');
    let first = addresses.next()?;
    let column = first.starts_with('$');
    let row = first.trim_start_matches('$').contains('$');
    let (column, row) = match (column, row) {
        (false, false) => (true, true),
        (true, true) => (false, true),
        (false, true) => (true, false),
        (true, false) => (false, false),
    };
    let format = |addr: &str| {
        let cell = Cell::parse(addr)?;
        Some(format!(
            "{}{}{}{}",
            if column { "$" } else { "" },
            ro_calc::column_name(cell.column),
            if row { "$" } else { "" },
            cell.row + 1
        ))
    };
    let mut out = format(first)?;
    if let Some(last) = addresses.next() {
        out.push(':');
        out.push_str(&format(last)?);
    }
    addresses.next().is_none().then_some((start..end, out))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nested_calls_ignore_strings_arrays_and_decimal_commas() {
        for (s, key, n) in [
            ("=ЕСЛИ(2,5;СУММ(A1;", "SUM", 1),
            ("=ЕСЛИ(2,5;СУММ(A1;A2);", "IF", 2),
            ("=ЕСЛИ(\"a;b\";{1;2};", "IF", 2),
            ("=СУММ('План; 1'!A1", "SUM", 0),
        ] {
            let (e, i) = call(s, Language::Russian).unwrap();
            assert_eq!((e.name, i), (key, n));
        }
        assert_eq!(call("=IF(A1,SUM(A1,A2),", Language::English).unwrap().1, 2);
    }
    #[test]
    fn cycle_preserves_sheet_name_and_quoted_text() {
        let mut s = "=СУММ('Май'!A1:B4".to_owned();
        for suffix in ["$A$1:$B$4", "A$1:B$4", "$A1:$B4", "A1:B4"] {
            let (span, addr) = cycle(&s, s.chars().count()).unwrap();
            s.replace_range(span, &addr);
            assert_eq!(s, format!("=СУММ('Май'!{suffix}"));
        }
        assert!(cycle("=\"A1\"", 4).is_none());
    }
}
