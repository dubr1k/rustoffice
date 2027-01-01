//! Один разбор для подсветки и правописания исходного кода.
mod lexer;
mod structure;
pub use structure::{Issue, first_issue};

pub use lexer::{Kind, State, advance, scan};

use crate::{CodeLanguage as Lang, Source, Syntax};
use std::ops::Range;

/// Проверяем сообщения и комментарии. Ключи и имена объектов менять нельзя.
fn is_message(line: &str, part: &Range<usize>, lang: Lang, continued: bool) -> bool {
    let literal = &line[part.clone()];
    let after = line[part.end..].trim_start();
    let before = line[..part.start].trim_end();
    match lang {
        // Если двоеточие может быть на следующей строке, требуется
        // явное начало значения. Ключи словарей оставляем без правок.
        Lang::Json => {
            !after.starts_with(':') && (!after.is_empty() || before.ends_with([':', '[']))
        }
        Lang::Yaml | Lang::Python => !after.starts_with(':'),
        Lang::JavaScript | Lang::TypeScript => {
            !after.starts_with(':')
                && !continued
                && (!literal.starts_with('`') || (literal.len() > 1 && literal.ends_with('`')))
        }
        Lang::Toml => !after.starts_with('=') && !line.trim_start().starts_with('['),
        Lang::Sql => literal.starts_with('\''),
        Lang::Shell => !continued && !literal.contains('`') && !literal.contains("$("),
        Lang::C | Lang::Cpp => !line.trim_start().starts_with("#include"),
        _ => true,
    }
}

/// Пропускаем вставки вида `{name}`, `${expr}`, `$var` и встроенный код
/// в комментариях. Границы слов сохраняем в координатах исходника.
fn literal_parts(text: &str, comment: bool, mut emit: impl FnMut(Range<usize>)) {
    let mut from = 0;
    let mut chars = text.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        match c {
            '{' if !comment => {
                let mut depth = 1;
                for (_, ch) in chars.by_ref() {
                    if ch == '{' {
                        depth += 1;
                    }
                    if ch == '}' {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                }
            }
            '$' if !comment
                && chars
                    .peek()
                    .is_some_and(|(_, c)| c.is_alphabetic() || *c == '_') =>
            {
                while chars
                    .next_if(|(_, c)| c.is_alphanumeric() || *c == '_')
                    .is_some()
                {}
            }
            '`' if comment => {
                if !chars.any(|(_, c)| c == '`') {
                    break;
                }
            }
            _ => continue,
        }
        let end = if c == '{' && text[from..at].ends_with('$') {
            at - 1
        } else {
            at
        };
        if from < end {
            emit(from..end);
        }
        from = chars.peek().map_or(text.len(), |&(index, _)| index);
    }
    if from < text.len() {
        emit(from..text.len());
    }
}

/// Диапазоны относительно начала одной строки. Состояние берётся из
/// предшествующей строки, как при подсветке многострочного комментария.
pub fn prose_line(line: &str, lang: Lang, state: &mut State, mut emit: impl FnMut(Range<usize>)) {
    if lang == Lang::Plain {
        if !line.is_empty() {
            emit(0..line.len());
        }
        return;
    }
    let continuation = matches!(state, State::String(_));
    scan(line, lang, state, |part, kind| {
        let text = &line[part.clone()];
        let body = match kind {
            Kind::Comment => text.trim_start_matches(['#', '/', '*', '-']),
            Kind::String if is_message(line, &part, lang, continuation && part.start == 0) => {
                text.trim_matches(['"', '\'', '`'])
            }
            _ => return,
        };
        let start = part.start + (body.as_ptr() as usize - text.as_ptr() as usize);
        literal_parts(body, kind == Kind::Comment, |r| {
            emit(start + r.start..start + r.end)
        });
    });
}

/// Для фоновой проверки всего файла.
pub fn prose(source: &Source) -> Vec<Range<usize>> {
    let Syntax::Code(lang) = source.syntax() else {
        return Vec::new();
    };
    let mut parts = Vec::new();
    let mut state = State::default();
    let mut at = 0;
    for raw in source.text().split_inclusive('\n') {
        prose_line(
            raw.trim_end_matches(['\r', '\n']),
            lang,
            &mut state,
            |part| {
                parts.push(at + part.start..at + part.end);
            },
        );
        at += raw.len();
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;
    fn strings(text: &str, lang: Lang) -> Vec<&str> {
        let src = Source::new(text).with_syntax(Syntax::Code(lang));
        prose(&src)
            .into_iter()
            .map(|r| text[r].trim())
            .filter(|s| !s.is_empty())
            .collect()
    }
    #[test]
    fn skipping_rust_lines_preserves_the_full_lexer_state() {
        for size in [0, 1, 124, 127, 128, 4096] {
            for tail in [
                "// /*",
                "/*",
                "/* /* */",
                "*/",
                "let x = 1;",
                "r##\"текст",
                "\"##",
                "'a",
                "`строка",
                " / \"\\",
                "я//\"",
            ] {
                let text = format!("{}{}", " ".repeat(size), tail);
                for mut expected in [
                    State::Plain,
                    State::Block(1),
                    State::Raw("\"##"),
                    State::String("\""),
                ] {
                    let mut fast = expected;
                    scan(&text, Lang::Rust, &mut expected, |_, _| {});
                    advance(&text, Lang::Rust, &mut fast);
                    assert_eq!(fast, expected, "отступ {size}, {tail:?}");
                }
            }
        }
    }

    #[test]
    fn only_messages_and_comments_are_checked() {
        assert_eq!(
            strings(
                "превет = f'🙂 превет {имя}' #ошипка\r\nprint(превет)",
                Lang::Python
            ),
            ["🙂 превет", "ошипка"]
        );
        assert_eq!(
            strings(
                "const wrld = `Hello ${wrld}!`; // wrld `fn`",
                Lang::TypeScript
            ),
            ["Hello", "!", "wrld"]
        );
        assert_eq!(strings("{\"wrld\": \"превет\"}", Lang::Json), ["превет"]);
        assert_eq!(
            strings("SELECT \"ошипка\", 'превет' -- wrld", Lang::Sql),
            ["превет", "wrld"]
        );
        assert_eq!(
            strings("превет # мир\r\nwrld", Lang::Plain),
            ["превет # мир", "wrld"]
        );
    }

    #[test]
    fn dynamic_code_and_keys_are_excluded() {
        assert_eq!(
            strings(
                "# recieve\necho \"$(recieve)\"\necho ${var#recieve}",
                Lang::Shell
            ),
            ["recieve"]
        );
        assert_eq!(
            strings(
                "// recieve\nconst x = `hello ${\nrecieve()\n}`;",
                Lang::TypeScript
            ),
            ["recieve"]
        );
        assert_eq!(
            strings("{\n\"recieve\"\n: \"превет\"\n}", Lang::Json),
            ["превет"]
        );
        assert_eq!(
            strings("item = {\"recieve\": \"превет\"}", Lang::Python),
            ["превет"]
        );
    }

    #[test]
    fn multi_line_ranges_keep_utf8_offsets_and_nesting() {
        assert_eq!(
            strings(
                "/* привет\r\n/* превет */\n мир */ let wrld = \"текст\";",
                Lang::Rust
            ),
            ["привет", "превет */", "мир */", "текст"]
        );
        assert_eq!(
            strings("doc = \"\"\"превет\nwrld\"\"\"; pass", Lang::Python),
            ["превет", "wrld"]
        );
    }
}
