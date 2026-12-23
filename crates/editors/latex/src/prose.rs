//! Текст для читателя в исходнике: по нему проверяют правописание.

use std::ops::Range;

use ro_source::Source;

use crate::contents::CITATIONS;
use crate::token::TokenKind;
use crate::{Code, bibliography, nesting};

/// Команды, в аргументах которых стоят имена, размеры и настройки.
const SETTINGS: [&str; 62] = [
    "begin",
    "end",
    "label",
    "ref",
    "eqref",
    "pageref",
    "autoref",
    "nameref",
    "cref",
    "Cref",
    "vref",
    "input",
    "include",
    "subfile",
    "import",
    "subimport",
    "includegraphics",
    "graphicspath",
    "bibliography",
    "bibliographystyle",
    "addbibresource",
    "documentclass",
    "usepackage",
    "RequirePackage",
    "hspace",
    "vspace",
    "setlength",
    "addtolength",
    "setcounter",
    "addtocounter",
    "color",
    "definecolor",
    "colorlet",
    "pagestyle",
    "thispagestyle",
    "pagenumbering",
    "bibitem",
    "rule",
    "selectlanguage",
    "hypersetup",
    "geometry",
    "lstset",
    "lstinputlisting",
    "verbatiminput",
    "url",
    "path",
    "href",
    "newcounter",
    "newlength",
    "linespread",
    "fontsize",
    "usetikzlibrary",
    "tikzset",
    "captionsetup",
    "multicolumn",
    "cline",
    "cmidrule",
    "textcolor",
    "colorbox",
    "resizebox",
    "scalebox",
    "hyphenation",
];

/// Команды, у которых последний аргумент всё же виден читателю.
fn shows_last(name: &str) -> bool {
    matches!(
        name,
        "multicolumn" | "textcolor" | "colorbox" | "href" | "resizebox" | "scalebox"
    )
}

/// Окружения с формулами, рисунками и кодом.
const SILENT: [&str; 20] = [
    "equation",
    "equation*",
    "align",
    "align*",
    "gather",
    "gather*",
    "multline",
    "multline*",
    "flalign",
    "flalign*",
    "alignat",
    "alignat*",
    "eqnarray",
    "eqnarray*",
    "math",
    "displaymath",
    "tikzpicture",
    "pgfpicture",
    "picture",
    "filecontents",
];

/// Участки исходника, которые читатель увидит как обычный текст.
pub fn prose(source: &Source) -> Vec<Range<usize>> {
    let text = source.text();
    if bibliography::is_bibliography(text) {
        return Vec::new();
    }
    let code = Code::new(text);
    let mut output: Vec<Range<usize>> = Vec::new();
    // До начала документа в файле с классом виден только заголовок.
    let mut is_preamble = text.contains("\\begin{document}");
    let mut math: Option<TokenKind> = None;
    let mut is_formula = false;
    let mut index = 0;
    while let Some(token) = code.tokens().get(index) {
        if let Some(next) = nesting::after_definition(&code, index) {
            index = next.max(index + 1);
            continue;
        }
        match token.kind {
            TokenKind::Command => {
                let name = code.command(index).unwrap_or_default();
                if name == "begin"
                    && let Some((own, next)) = code.group(index + 1)
                {
                    let own = code.slice(own).trim();
                    if own == "document" {
                        is_preamble = false;
                    }
                    if SILENT.contains(&own) {
                        index = after_environment(&code, next, own);
                        continue;
                    }
                    index = after_settings(&code, next, false);
                    continue;
                }
                if is_preamble
                    && matches!(name, "title" | "author" | "date")
                    && let Some((own, next)) = code.group(index + 1)
                {
                    words(&code, own, &mut output);
                    index = next;
                    continue;
                }
                if SETTINGS.contains(&name) || CITATIONS.contains(&name) {
                    index = after_settings(&code, index + 1, shows_last(name));
                    continue;
                }
            }
            TokenKind::Dollar | TokenKind::DoubleDollar => {
                math = match math {
                    Some(kind) if kind == token.kind => None,
                    Some(kind) => Some(kind),
                    None => Some(token.kind),
                };
            }
            // Незакрытая формула дальше абзаца не идёт.
            TokenKind::Paragraph => (math, is_formula) = (None, false),
            TokenKind::Symbol => match code.word(index) {
                "\\[" | "\\(" => is_formula = true,
                "\\]" | "\\)" => is_formula = false,
                _ => {}
            },
            TokenKind::Text if !is_preamble && math.is_none() && !is_formula => {
                push(&code, index, &mut output);
            }
            _ => {}
        }
        index += 1;
    }
    output
}

fn words(code: &Code<'_>, tokens: Range<usize>, output: &mut Vec<Range<usize>>) {
    for index in tokens {
        if code.kind(index) == Some(TokenKind::Text) {
            push(code, index, output);
        }
    }
}

/// Соседние слова складываются в один участок.
fn push(code: &Code<'_>, index: usize, output: &mut Vec<Range<usize>>) {
    let range = code.place(index..index + 1);
    if let Some(last) = output.last_mut()
        && index > 0
        && code.kind(index - 1) == Some(TokenKind::Blank)
        && code.place(index - 1..index).start == last.end
    {
        last.end = range.end;
        return;
    }
    output.push(range);
}

fn after_settings(code: &Code<'_>, index: usize, shows_last: bool) -> usize {
    let (_, mut index) = code.star(index);
    let mut last = None;
    loop {
        if let Some((_, next)) = code.option(index) {
            index = next;
        } else if let Some((_, next)) = code.group(index) {
            // Скобки на следующей строке — уже обычный текст.
            let between = code.slice(index..code.skip(index));
            if between.contains('\n') {
                break;
            }
            last = Some(index);
            index = next;
        } else {
            break;
        }
    }
    match last {
        Some(last) if shows_last => last,
        _ => index,
    }
}

/// Номер знака после `\end` этого окружения.
fn after_environment(code: &Code<'_>, mut index: usize, name: &str) -> usize {
    while index < code.tokens().len() {
        if code.command(index) == Some("end")
            && let Some((own, next)) = code.group(index + 1)
            && code.slice(own).trim() == name
        {
            return next;
        }
        index += 1;
    }
    index
}

/// Разделено ли слово командой: `\textbf{З}аголовок`, `пере\-нос`. Проверять
/// его части по отдельности нельзя.
pub fn is_split(source: &Source, word: &Range<usize>) -> bool {
    let text = source.text();
    let (before, after) = (&text[..word.start], &text[word.end..]);
    let is_accent = |text: &str| {
        let mut symbols = text.chars().rev();
        let mark = symbols.next();
        mark.is_some_and(|mark| "'`^\"~=.-".contains(mark)) && symbols.next() == Some('\\')
    };
    before.ends_with(['}', '{']) && {
        let head = before.trim_end_matches(['}', '{']);
        head.ends_with(char::is_alphanumeric) && before.ends_with('}')
    } || is_accent(before)
        || before.ends_with("\"-")
        || before.ends_with("\"=")
        || after.starts_with("\\-")
        || after.starts_with("\\'")
        || after.starts_with("\"-")
        || after.starts_with("\"=")
        || after.starts_with('{')
        || after
            .strip_prefix('}')
            .is_some_and(|rest| rest.starts_with(char::is_alphanumeric))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_readable_text_is_prose() {
        let text = "\\documentclass{article}\\title{Тема}\n\\begin{document}\n\
                    Текст \\textbf{важный} $x$ \\label{one}\\ref{two} \\textcolor{red}{слово}\n\
                    \\begin{equation}a\\end{equation}\\begin{tabular}{lcr}ячейка\\end{tabular}\n\
                    % примечание\n\\end{document}";
        let source = Source::new(text);
        let found: Vec<&str> = prose(&source).into_iter().map(|at| &text[at]).collect();
        assert_eq!(found, ["Тема", "Текст", "важный", "слово", "ячейка"]);
    }

    #[test]
    fn commands_inside_a_word_split_it() {
        let source = Source::new("\\textbf{З}аголовок и слово пере\\-нос");
        let text = source.text();
        let place = |word: &str| {
            let at = text.find(word).unwrap();
            at..at + word.len()
        };
        assert!(is_split(&source, &place("аголовок")));
        assert!(is_split(&source, &place("пере")));
        assert!(!is_split(&source, &place("слово")));
    }
}
