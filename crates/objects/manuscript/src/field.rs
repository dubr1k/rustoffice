//! Коды полей Word: что можно переносить и куда ведёт ссылка.

/// Поля, которые запускают программы, макросы или обращаются к другим файлам.
/// Из чужого файла переносится только показанный результат.
const UNSAFE: [&str; 13] = [
    "DDE",
    "DDEAUTO",
    "MACROBUTTON",
    "INCLUDE",
    "INCLUDETEXT",
    "INCLUDEPICTURE",
    "IMPORT",
    "LINK",
    "EMBED",
    "DATABASE",
    "CONTROL",
    "HTMLACTIVEX",
    "ADDIN",
];

/// Можно ли перенести поле вместе с кодом.
pub fn is_safe(code: &str) -> bool {
    let name = code.split_whitespace().next().unwrap_or_default();
    !name.is_empty() && !UNSAFE.iter().any(|known| known.eq_ignore_ascii_case(name))
}

/// Адрес поля `HYPERLINK` или `#закладка`.
pub fn link(code: &str) -> Option<String> {
    let mut words = words(code).into_iter();
    if !words.next()?.eq_ignore_ascii_case("HYPERLINK") {
        return None;
    }
    let (mut address, mut place) = (String::new(), String::new());
    while let Some(word) = words.next() {
        match word.to_ascii_lowercase().as_str() {
            "\\l" => place = words.next().unwrap_or_default(),
            // У этих ключей есть своё значение.
            "\\o" | "\\t" => {
                words.next();
            }
            other if other.starts_with('\\') && other.len() == 2 => {}
            _ if address.is_empty() => address = word,
            _ => {}
        }
    }
    if !place.is_empty() {
        address = format!("{address}#{place}");
    }
    (!address.is_empty()).then_some(address)
}

/// Код поля для ссылки: обратное к [`link`].
pub fn link_code(target: &str) -> String {
    let quote = |text: &str| text.replace('\\', "\\\\").replace('"', "%22");
    match target.split_once('#') {
        Some(("", place)) => format!("HYPERLINK \\l \"{}\"", quote(place)),
        Some((address, place)) => {
            format!("HYPERLINK \"{}\" \\l \"{}\"", quote(address), quote(place))
        }
        None => format!("HYPERLINK \"{}\"", quote(target)),
    }
}

/// Слова кода. Кавычки объединяют слова, двойная косая черта в них — одна.
fn words(code: &str) -> Vec<String> {
    let mut output = Vec::new();
    let mut word = String::new();
    let mut is_quoted = false;
    let mut symbols = code.chars().peekable();
    while let Some(symbol) = symbols.next() {
        match symbol {
            '"' | '“' | '”' => {
                if is_quoted {
                    output.push(std::mem::take(&mut word));
                }
                is_quoted = !is_quoted;
            }
            '\\' if is_quoted && matches!(symbols.peek(), Some('\\' | '"')) => {
                word.extend(symbols.next());
            }
            other if other.is_whitespace() && !is_quoted => {
                if !word.is_empty() {
                    output.push(std::mem::take(&mut word));
                }
            }
            other => word.push(other),
        }
    }
    if !word.is_empty() {
        output.push(word);
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_are_read_and_written() {
        for target in [
            "https://example.org/a?b=1",
            "#Глава",
            "https://example.org/#c",
        ] {
            assert_eq!(link(&link_code(target)).as_deref(), Some(target));
        }
        let code = r#" HYPERLINK "file:\\\\srv\\a b" \o "Tip" \t "_blank" "#;
        assert_eq!(link(code).as_deref(), Some(r"file:\\srv\a b"));
        assert_eq!(link("PAGE"), None);
    }

    #[test]
    fn dangerous_fields_are_known() {
        assert!(is_safe(" PAGE \\* MERGEFORMAT"));
        assert!(!is_safe("ddeauto c:\\\\windows\\\\system32\\\\cmd.exe"));
        assert!(!is_safe("  "));
    }
}
