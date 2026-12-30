//! Текст формулы во время ввода: подсказка функций и адреса в тексте.
//! Разбор приблизительный, окончательный выполняет движок.

pub(crate) mod context;
pub(crate) mod help;
pub(crate) mod library;

use std::ops::Range as Span;

use ro_calc::{Range, SheetId, catalog, is_implemented};
use ro_i18n::Language;
use ro_sheets::Workbook;

pub(crate) struct Suggestion {
    pub name: &'static str,
    pub entry: &'static catalog::Entry,
    /// Движок умеет её вычислять.
    pub is_supported: bool,
}

/// Начатое перед кареткой имя функции.
pub(crate) fn prefix(text: &str, cursor: usize) -> Option<Span<usize>> {
    if !text.starts_with('=') {
        return None;
    }
    let end = text
        .char_indices()
        .nth(cursor)
        .map_or(text.len(), |(at, _)| at);
    let head = &text[..end];
    if head.matches('"').count() % 2 == 1 {
        return None;
    }
    let is_name = |symbol: char| symbol.is_alphanumeric() || matches!(symbol, '.' | '_');
    let start = head
        .char_indices()
        .rev()
        .take_while(|(_, symbol)| is_name(*symbol))
        .last()
        .map(|(at, _)| at)?;
    let word = &head[start..];
    let follows_name = head[..start].ends_with(['$', '!', '\'', '[', '@', '#']);
    let starts_well = word.starts_with(|symbol: char| symbol.is_alphabetic());
    (starts_well && !follows_name && word.chars().count() >= 2).then_some(start..end)
}

/// Функции с таким началом на языке пользователя. Английское имя подходит
/// при любом языке, как и при вводе.
pub(crate) fn suggestions(start: &str, language: Language, limit: usize) -> Vec<Suggestion> {
    let wanted = start.to_uppercase().replace('Ё', "Е");
    let name = |entry: &'static catalog::Entry| match language {
        Language::Russian if !entry.russian.is_empty() => entry.russian,
        _ => entry.name,
    };
    let mut found: Vec<&'static catalog::Entry> = catalog::entries()
        .iter()
        .filter(|entry| {
            name(entry).replace('Ё', "Е").starts_with(&wanted) || entry.name.starts_with(&wanted)
        })
        .collect();
    found.sort_by_key(|entry| {
        (
            !name(entry).replace('Ё', "Е").starts_with(&wanted),
            name(entry).len(),
            name(entry),
        )
    });
    let shown = found.into_iter().take(limit).map(|entry| Suggestion {
        name: name(entry),
        entry,
        is_supported: is_implemented(entry.name),
    });
    shown.collect()
}

/// Адреса текущего листа в тексте формулы по порядку, без повторов.
pub(crate) fn references(text: &str, own: bool, sheet: SheetId, book: &Workbook) -> Vec<Range> {
    let mut output: Vec<Range> = Vec::new();
    let Some(body) = text.strip_prefix('=') else {
        return output;
    };
    let mut quoted = false;
    let mut sheet_name = false;
    let mut word = String::new();
    for symbol in body.chars().chain([' ']) {
        if symbol == '"' && !sheet_name {
            quoted = !quoted;
        } else if symbol == '\'' && !quoted {
            sheet_name = !sheet_name;
        }
        let is_part = sheet_name
            || symbol.is_alphanumeric()
            || matches!(symbol, '$' | ':' | '!' | '.' | '_' | '\'');
        if is_part && !quoted {
            word.push(symbol);
            continue;
        }
        let token = std::mem::take(&mut word);
        // Имя перед скобкой — функция, даже если похоже на адрес.
        if token.is_empty() || symbol == '(' {
            continue;
        }
        let is_here = token.contains('!') || own;
        let range = match is_here {
            true => book.parse_range(&token, sheet),
            false => None,
        };
        if let Some((target, range)) = range
            && target == sheet
            && !output.contains(&range)
        {
            output.push(range);
        }
    }
    output
}

/// Можно ли после этого текста поставить адрес.
pub(crate) fn expects_reference(text: &str) -> bool {
    let last = text.trim_end().chars().last();
    text.starts_with('=')
        && last.is_some_and(|symbol| "=(;,+-*/^&<>:{ ".contains(symbol))
        && text.matches('"').count().is_multiple_of(2)
}

/// Дописывает закрывающие скобки, которые пользователь опустил.
pub(crate) fn close_brackets(text: &str) -> Option<String> {
    let mut depth = 0_i32;
    let mut quoted = false;
    for symbol in text.chars() {
        match symbol {
            '"' => quoted = !quoted,
            '(' if !quoted => depth += 1,
            ')' if !quoted => depth -= 1,
            _ => {}
        }
    }
    let count = usize::try_from(depth).ok().filter(|count| *count > 0)?;
    (!quoted).then(|| format!("{text}{}", ")".repeat(count)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn functions_are_suggested_in_both_languages() {
        let text = "=A1+СУМ";
        let span = prefix(text, 7).unwrap();
        assert_eq!(&text[span], "СУМ");
        let found = suggestions("сумм", Language::Russian, 8);
        assert_eq!(found[0].name, "СУММ");
        let found = suggestions("sumif", Language::Russian, 8);
        assert!(found.iter().any(|entry| entry.name == "СУММЕСЛИ"));
        assert_eq!(suggestions("SUMIF", Language::English, 2)[0].name, "SUMIF");
        assert_eq!(prefix("=\"СУМ", 5), None);
        assert_eq!(prefix("СУМ", 3), None);
        assert_eq!(prefix("=A", 2), None);
    }

    #[test]
    fn addresses_are_found_in_unfinished_formulas() {
        let book = Workbook::with_sheet("Лист1").unwrap();
        let sheet = book.first_sheet().unwrap();
        let found = references(
            "=СУММ($A$1:B2;C3)+Лист1!D4+\"E5\"+LOG10(",
            true,
            sheet,
            &book,
        );
        let shown: Vec<String> = found.iter().map(Range::to_string).collect();
        assert_eq!(shown, ["A1:B2", "C3", "D4"]);
        let spaced = Workbook::with_sheet("План 1").unwrap();
        let other = references(
            "=SUM('План 1'!B4:B9",
            false,
            spaced.first_sheet().unwrap(),
            &spaced,
        );
        assert_eq!(
            other.iter().map(Range::to_string).collect::<Vec<_>>(),
            ["B4:B9"]
        );
        assert!(expects_reference("=СУММ("));
        assert!(!expects_reference("=A1"));
        assert_eq!(
            close_brackets("=СУММ(A1;\"(\"").as_deref(),
            Some("=СУММ(A1;\"(\")")
        );
        assert_eq!(close_brackets("=A1"), None);
    }
}
