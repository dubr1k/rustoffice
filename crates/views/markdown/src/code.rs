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

fn string_len(rest: &str, quote: char, language: Lang) -> usize {
    let multi = matches!(
        language,
        Lang::Python | Lang::Swift | Lang::Kotlin | Lang::Toml
    ) && (rest.starts_with("\"\"\"") || rest.starts_with("'''"));
    let size = if multi { 3 } else { 1 };
    let mut escaped = false;
    for (i, c) in rest.char_indices().skip(size) {
        if escaped {
            escaped = false;
            continue;
        }
        if c == '\\' {
            escaped = true;
            continue;
        }
        if c == '\n' && !multi && quote != '`' {
            return i;
        }
        if c == quote && rest[i..].starts_with(&rest[..size]) {
            return i + size;
        }
    }
    rest.len()
}

fn highlight(text: &str, language: Lang) -> Inks {
    let mut out = Inks::new();
    if language == Lang::Plain {
        return out;
    }
    let hash = matches!(
        language,
        Lang::Python | Lang::Shell | Lang::Toml | Lang::Yaml
    );
    let slash = !hash && !matches!(language, Lang::Sql | Lang::Json);
    let mut pos = 0;
    while pos < text.len() && out.len() < 200_000 {
        let rest = &text[pos..];
        let Some(c) = rest.chars().next() else { break };
        let (size, ink) = if (hash && c == '#')
            || (slash && rest.starts_with("//"))
            || (language == Lang::Sql && rest.starts_with("--"))
        {
            (rest.find('\n').unwrap_or(rest.len()), Ink::Comment)
        } else if (slash || language == Lang::Sql) && rest.starts_with("/*") {
            (
                rest[2..].find("*/").map_or(rest.len(), |n| n + 4),
                Ink::Comment,
            )
        } else if language == Lang::Rust
            && c == '\''
            && rest[1..].starts_with(|ch: char| ch.is_alphabetic() || ch == '_')
            && rest[1..].chars().nth(1) != Some('\'')
        {
            pos += 1;
            continue;
        } else if matches!(c, '\'' | '"' | '`') {
            (string_len(rest, c, language), Ink::Formula)
        } else if c.is_alphanumeric() || c == '_' {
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
        out.push((pos..pos + size, ink));
        pos += size;
    }
    out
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
