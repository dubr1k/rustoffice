//! Символы, которых нет в XML, Excel записывает как `_x000D_`.

use std::borrow::Cow;

use ro_codecs::xml::escape_text;

fn escape_at(text: &str) -> Option<u32> {
    let code = text.strip_prefix("_x")?.get(..5)?.strip_suffix('_')?;
    code.bytes()
        .all(|byte| byte.is_ascii_hexdigit())
        .then_some(())?;
    u32::from_str_radix(code, 16).ok()
}

pub fn decode(text: &str) -> Cow<'_, str> {
    if !text.contains("_x") {
        return Cow::Borrowed(text);
    }
    let mut output = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("_x") {
        output.push_str(&rest[..at]);
        rest = &rest[at..];
        match escape_at(rest).and_then(char::from_u32) {
            Some(symbol) => {
                output.push(symbol);
                rest = &rest[7..];
            }
            None => {
                output.push_str("_x");
                rest = &rest[2..];
            }
        }
    }
    output.push_str(rest);
    Cow::Owned(output)
}

pub fn encode(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    for (at, symbol) in text.char_indices() {
        match symbol {
            '_' if escape_at(&text[at..]).is_some() => output.push_str("_x005F_"),
            '\t' | '\n' => output.push(symbol),
            other if (other as u32) < 0x20 || matches!(other, '\u{FFFE}' | '\u{FFFF}') => {
                output.push_str(&format!("_x{:04X}_", other as u32));
            }
            other => output.push(other),
        }
    }
    escape_text(&output)
}

/// Текст для атрибута: перевод строки там записывают кодом. Кавычки и
/// угловые скобки экранирует тот, кто вызвал.
pub(crate) fn escape_marks(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    for (at, symbol) in text.char_indices() {
        match symbol {
            '_' if escape_at(&text[at..]).is_some() => output.push_str("_x005F_"),
            other if (other as u32) < 0x20 => {
                output.push_str(&format!("_x{:04X}_", other as u32));
            }
            other => output.push(other),
        }
    }
    output
}

/// Нужен ли `xml:space="preserve"`.
pub(crate) fn space(text: &str) -> &'static str {
    let edge = |symbol: Option<char>| symbol.is_some_and(char::is_whitespace);
    if edge(text.chars().next()) || edge(text.chars().next_back()) || text.contains('\n') {
        " xml:space=\"preserve\""
    } else {
        ""
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_special_characters() {
        for text in [
            "a\rb",
            "_x000D_",
            "обычный_xтекст",
            "\u{1}",
            "_x",
            "я_x00_",
            "<&>",
        ] {
            let written = encode(text)
                .replace("&lt;", "<")
                .replace("&gt;", ">")
                .replace("&amp;", "&");
            assert_eq!(decode(&written), text);
        }
        assert_eq!(decode("a_x000D_b"), "a\rb");
        assert_eq!(encode("_x000D_"), "_x005F_x000D_");
    }
}
