//! Лексическая подсветка исходников. Даже незавершённый файл остаётся обычным текстом.
use crate::grammar::{Grammar, Ink, Inks};
use ro_markdown::{CodeLanguage as Lang, MarkdownTransaction, Selection, Source, Syntax};
use std::ops::Range;

pub fn grammar(language: Lang) -> &'static Grammar {
    // Грамматики статические, состояние прокрутки и выделения остаётся у вкладки.
    macro_rules! profiles {
        ($($kind:ident),+) => {
            match language {
                $(Lang::$kind => { static PROFILE: Grammar = Grammar {
                    id: stringify!($kind),
                    inks: |text| highlight(text, Lang::$kind),
                    enter, prose: |_| Vec::new(),
                    step: if matches!(Lang::$kind, Lang::Go | Lang::Plain) { "\t" } else { "    " },
                }; &PROFILE }),+
            }
        };
    }
    profiles!(
        Plain, Python, Rust, C, Cpp, Swift, JavaScript, TypeScript, Java, Kotlin, Go, CSharp,
        Shell, Sql, Json, Yaml, Toml
    )
}

fn enter(source: &Source, selection: &Selection, line: Range<usize>) -> MarkdownTransaction {
    let end = selection.range().start.clamp(line.start, line.end);
    let prefix = &source.text()[line.start..end];
    let indent = &prefix[..prefix.len() - prefix.trim_start_matches([' ', '\t']).len()];
    let mut next = format!("\n{indent}");
    if let Syntax::Code(language) = source.syntax()
        && language != Lang::Plain
    {
        let before = prefix.trim_end();
        if before.ends_with(['{', '[', '(']) || language == Lang::Python && before.ends_with(':') {
            next.push_str(if indent.contains('\t') {
                "\t"
            } else {
                grammar(language).step
            });
        }
    }
    source.insert_text(selection, &next)
}

fn keyword(word: &str, language: Lang) -> bool {
    let words = match language {
        Lang::Plain => return false,
        Lang::Python => "and as assert async await break class continue def del elif else except False finally for from global if import in is lambda match case None nonlocal not or pass raise return True try while with yield",
        Lang::Rust => "as async await break const continue crate dyn else enum extern false fn for if impl in let loop match mod move mut pub ref return self Self static struct super trait true type unsafe use where while",
        Lang::Swift => "actor as async await break case catch class continue default defer do else enum extension false for func guard if import in init let nil private protocol public return self static struct switch throw throws true try var where while",
        Lang::Sql => return "select from where group by order as sum count avg having join on inner left right outer and or not null insert into update set delete create table with union all limit distinct case when then end".split_whitespace().any(|w| word.eq_ignore_ascii_case(w)),
        Lang::Shell => "case do done echo elif else end esac export fi for function if in local return set then until while",
        Lang::Json | Lang::Yaml | Lang::Toml => "true false null",
        _ => "abstract as async await bool boolean break byte case catch char class const constexpr continue default delete double else enum export extends false final finally float for fun func function if implements import in int interface let long namespace new null package private protected public return static string struct switch template this throw true try type typeof unsigned using var virtual void while yield auto include define",
    };
    words.split_ascii_whitespace().any(|w| w == word)
}

/// Состояние перед первым байтом строки. Одиночные кавычки переносятся
/// через перевод строки только при экранировании.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Default)]
pub(crate) enum State {
    #[default]
    Plain,
    Block(usize),
    String(&'static str),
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

fn highlight(text: &str, language: Lang) -> Inks {
    let mut out = Inks::new();
    let mut state = State::default();
    let mut at = 0;
    for raw in text.split_inclusive('\n') {
        let from = out.len();
        scan(
            raw.trim_end_matches(['\n', '\r']),
            language,
            &mut state,
            Some(&mut out),
        );
        for (span, _) in &mut out[from..] {
            span.start += at;
            span.end += at;
        }
        at += raw.len();
    }
    out
}

/// Без приёмника нужен только переход между состояниями. Не ищем ключевые
/// слова и не создаём участки для невидимых строк.
pub(crate) fn scan(text: &str, language: Lang, state: &mut State, mut output: Option<&mut Inks>) {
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
    while pos < text.len() {
        let rest = &text[pos..];
        let Some(c) = rest.chars().next() else { break };
        let (size, ink) = if let State::Block(depth) = *state {
            (comment(rest, 0, depth, nested, state), Ink::Comment)
        } else if let State::String(delimiter) = *state {
            (quoted(rest, 0, delimiter, state), Ink::Formula)
        } else if (hash && c == '#')
            || (slash && rest.starts_with("//"))
            || (language == Lang::Sql && rest.starts_with("--"))
        {
            (rest.len(), Ink::Comment)
        } else if (slash || language == Lang::Sql) && rest.starts_with("/*") {
            (comment(rest, 2, 1, nested, state), Ink::Comment)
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
                Ink::Formula,
            )
        } else if output.is_some() && (c.is_alphanumeric() || c == '_') {
            let size = rest
                .find(|ch: char| !ch.is_alphanumeric() && ch != '_')
                .unwrap_or(rest.len());
            let word = &rest[..size];
            let after = &rest[size..];
            let ink = if c.is_ascii_digit() {
                Ink::Name
            } else if keyword(word, language) {
                Ink::Command
            } else if after.starts_with(['(', '!']) {
                Ink::Title
            } else if c.is_uppercase() {
                Ink::Name
            } else {
                pos += size;
                continue;
            };
            (size, ink)
        } else {
            pos += c.len_utf8();
            continue;
        };
        if let Some(out) = &mut output
            && out.len() < 200_000
        {
            out.push((pos..pos + size, ink));
        }
        pos += size;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unicode_strings_and_comments_keep_byte_offsets() {
        for (language, text) in [
            (Lang::Python, "def имя():\n    return '#🙂' # ответ"),
            (
                Lang::Rust,
                "fn id<'a>(s: &'a str) { let x = \"//\"; } // текст",
            ),
            (Lang::Cpp, "int main() { return 42; } /* 🙂 */"),
            (Lang::Swift, "func greet() { print(\"🙂\") } // ok"),
        ] {
            let spans = highlight(text, language);
            assert_eq!(spans[0].1, Ink::Command);
            assert_eq!(spans.last().unwrap().1, Ink::Comment);
            assert!(spans.iter().all(|(r, _)| text.get(r.clone()).is_some()));
            assert!(spans.windows(2).all(|s| s[0].0.end <= s[1].0.start));
        }
    }
    #[test]
    fn python_indent_keeps_crlf_and_tabs() {
        let source = Source::new("x\r\n\tif ok:").with_syntax(Syntax::Code(Lang::Python));
        let end = source.text().len();
        let change = enter(&source, &Selection::caret(end), 3..end);
        assert_eq!(change.operations[0].with, "\r\n\t\t");
    }
}
