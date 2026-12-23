//! Текст для читателя из знаков исходника.

use std::ops::Range;

use crate::Code;
use crate::token::TokenKind;

/// Команды, аргументы которых читателю не показывают.
const SILENT: [&str; 8] = [
    "label",
    "footnote",
    "thanks",
    "index",
    "vspace",
    "hspace",
    "protect",
    "footnotemark",
];

/// Слова из знаков `tokens` без команд и скобок.
pub fn plain(code: &Code<'_>, tokens: Range<usize>) -> String {
    let mut output = String::new();
    let mut index = tokens.start;
    while index < tokens.end {
        let word = code.word(index);
        match code.kind(index) {
            Some(TokenKind::Command) => {
                let name = &word[1..];
                if SILENT.contains(&name) {
                    let (_, next) = code.star(index + 1);
                    if let Some((_, next)) = code.group(next) {
                        index = next;
                        continue;
                    }
                } else if name == "texorpdfstring"
                    && let Some((_, next)) = code.group(index + 1)
                {
                    // Второй аргумент и есть запись для оглавления.
                    index = next;
                    continue;
                }
                output.push_str(letter(name));
                // Пробел после имени команды в текст не входит.
                if code.kind(index + 1) == Some(TokenKind::Blank) {
                    index += 1;
                }
            }
            Some(TokenKind::Symbol) => match &word[1..] {
                "\\" | "" | "," | ";" | ":" | " " => output.push(' '),
                symbol if "%$&#_{}".contains(symbol) => output.push_str(symbol),
                _ => {}
            },
            Some(TokenKind::Tie) => output.push('\u{A0}'),
            Some(TokenKind::Blank | TokenKind::Paragraph) => output.push(' '),
            Some(TokenKind::Text) => output.push_str(&ligatures(word)),
            Some(
                TokenKind::Verbatim
                | TokenKind::OpenBracket
                | TokenKind::CloseBracket
                | TokenKind::Star
                | TokenKind::Sub
                | TokenKind::Sup,
            ) => output.push_str(word),
            _ => {}
        }
        index += 1;
    }
    let words: Vec<&str> = output
        .split([' ', '\n', '\r', '\t'])
        .filter(|word| !word.is_empty())
        .collect();
    words.join(" ")
}

/// Знаки, которые набирают командами.
pub fn letter(name: &str) -> &'static str {
    match name {
        "LaTeX" => "LaTeX",
        "TeX" => "TeX",
        "ldots" | "dots" | "textellipsis" => "…",
        "textemdash" => "—",
        "textendash" => "–",
        "textbackslash" => "\\",
        "textasciitilde" => "~",
        "textasciicircum" => "^",
        "textbar" => "|",
        "textless" => "<",
        "textgreater" => ">",
        "guillemotleft" | "guillemetleft" => "«",
        "guillemotright" | "guillemetright" => "»",
        "quotedblbase" => "„",
        "textquotedblleft" => "“",
        "textquotedblright" => "”",
        "textquoteleft" => "‘",
        "textquoteright" => "’",
        "copyright" | "textcopyright" => "©",
        "textregistered" => "®",
        "texttrademark" => "™",
        "S" | "textsection" => "§",
        "P" | "textparagraph" => "¶",
        "pounds" | "textsterling" => "£",
        "euro" | "texteuro" => "€",
        "textnumero" | "No" => "№",
        "textdegree" => "°",
        "textbullet" => "•",
        "aa" => "å",
        "AA" => "Å",
        "ae" => "æ",
        "AE" => "Æ",
        "oe" => "œ",
        "OE" => "Œ",
        "o" => "ø",
        "O" => "Ø",
        "ss" => "ß",
        "l" => "ł",
        "L" => "Ł",
        "i" => "ı",
        "j" => "ȷ",
        "slash" => "/",
        _ => "",
    }
}

/// Записи из двух и трёх знаков, которые шрифты и `babel` заменяют одним.
const LIGATURES: [(&str, &str); 13] = [
    ("\"---", "—"),
    ("\"--~", "—"),
    ("---", "—"),
    ("--", "–"),
    ("\"`", "„"),
    ("\"'", "“"),
    ("\"<", "«"),
    ("\">", "»"),
    ("\"=", "-"),
    ("\"-", "\u{AD}"),
    ("<<", "«"),
    (">>", "»"),
    ("``", "“"),
];

/// Заменяет сочетания знаками, которые увидит читатель.
pub(crate) fn ligatures(text: &str) -> String {
    if !text.contains(['-', '"', '<', '>', '`', '\'']) {
        return text.to_owned();
    }
    let mut output = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(symbol) = rest.chars().next() {
        let found = LIGATURES
            .iter()
            .find_map(|(from, to)| Some((rest.strip_prefix(from)?, *to)));
        let (next, with) = match found {
            Some(found) => found,
            None if rest.starts_with("''") => (&rest[2..], "”"),
            None => {
                match symbol {
                    '`' => output.push('‘'),
                    '\'' => output.push('’'),
                    symbol => output.push(symbol),
                }
                rest = &rest[symbol.len_utf8()..];
                continue;
            }
        };
        output.push_str(with);
        rest = next;
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_is_read_without_commands() {
        let text = r#"Глава \textbf{о} \LaTeX\ и "<словах"> --- 5\,\%\label{ch}"#;
        let code = Code::new(text);
        let all = 0..code.tokens().len();
        assert_eq!(plain(&code, all), "Глава о LaTeX и «словах» — 5 %");
    }
}
