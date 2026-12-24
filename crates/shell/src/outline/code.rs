//! Быстрые переходы по строкам объявлений. Полный разбор проекта не нужен.
use crate::outline::{Jump, OutlineItem};
use ro_markdown::CodeLanguage as Lang;

pub(super) fn declarations(text: &str, language: Lang) -> Vec<OutlineItem> {
    if matches!(language, Lang::Plain | Lang::Json | Lang::Yaml | Lang::Toml) {
        return Vec::new();
    }
    let mut at = 0;
    let mut items = Vec::new();
    for line in text.split_inclusive('\n') {
        let start = at;
        at += line.len();
        let body = line.trim();
        if body.is_empty()
            || ["//", "/*", "#", "*"]
                .iter()
                .any(|prefix| body.starts_with(prefix))
        {
            continue;
        }
        let mut words = body.split_whitespace();
        let kind = words.find(|word| {
            !matches!(
                *word,
                "pub"
                    | "pub(crate)"
                    | "public"
                    | "private"
                    | "internal"
                    | "static"
                    | "async"
                    | "export"
                    | "override"
                    | "final"
                    | "unsafe"
                    | "inline"
                    | "open"
            )
        });
        let named = matches!(
            kind,
            Some(
                "def"
                    | "class"
                    | "fn"
                    | "struct"
                    | "enum"
                    | "impl"
                    | "trait"
                    | "mod"
                    | "func"
                    | "function"
                    | "fun"
                    | "interface"
                    | "protocol"
                    | "namespace"
                    | "type"
            )
        );
        let method = matches!(language, Lang::C | Lang::Cpp | Lang::CSharp | Lang::Java)
            && body.ends_with('{')
            && body.contains('(')
            && !matches!(
                kind,
                Some("if" | "switch" | "for" | "while" | "catch" | "else")
            );
        if named || method {
            let title: String = body
                .trim_end_matches(['{', ':'])
                .trim_end()
                .chars()
                .take(100)
                .collect();
            items.push(OutlineItem::new(
                u8::from(line.starts_with([' ', '\t'])),
                title,
                Jump::Offset(start),
            ));
            if items.len() >= 4096 {
                break;
            }
        }
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn jumps_use_original_byte_offsets() {
        let text = "# имя\r\nclass Demo:\r\n    async def run(self):\r\n        pass";
        let items = declarations(text, Lang::Python);
        assert_eq!(items.len(), 2);
        assert_eq!(items[1].jump, Jump::Offset(text.find("    async").unwrap()));
    }

    #[test]
    #[ignore = "большие исходники в release"]
    fn declaration_jump_after_large_comment_and_long_line() {
        for mib in [1, 4, 20] {
            let tail = "\r\n*/\r\nfn target() {}";
            let size = mib * 1024 * 1024;
            let mut text = format!("/*\r\n{}\r\n", "я".repeat(65536));
            let part = " * Многострочный комментарий\r\n";
            text.push_str(&part.repeat((size - text.len() - tail.len()) / part.len()));
            text.push_str(&" ".repeat(size - text.len() - tail.len()));
            text.push_str(tail);
            for prefix in ["", "// имя\r\n"] {
                text.insert_str(0, prefix);
                let items = declarations(&text, Lang::Rust);
                assert_eq!(items.len(), 1);
                assert_eq!(items[0].jump, Jump::Offset(text.find("fn target").unwrap()));
            }
        }
    }
}
