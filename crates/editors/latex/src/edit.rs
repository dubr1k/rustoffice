//! Правки исходника LaTeX.

use std::ops::Range;

use ro_i18n::Phrase;
use ro_source::{EditError, Selection, Source, SourceTransaction};

use crate::contents;

/// Меняет название раздела. Команда, метка и краткое название остаются.
pub fn set_title(
    source: &Source,
    index: usize,
    title: &str,
) -> Result<SourceTransaction, EditError> {
    let is_paired = title
        .chars()
        .try_fold(0_usize, |depth, symbol| match symbol {
            '{' => Some(depth + 1),
            '}' => depth.checked_sub(1),
            _ => Some(depth),
        });
    if is_paired != Some(0) || title.contains(['\n', '\r', '%']) {
        return Err(EditError::InvalidText(Phrase::new(
            "название раздела занимает одну строку, скобки в нём парные",
            "a section title takes a single line and has balanced brackets",
        )));
    }
    let found = contents(source.text());
    let section = found.sections.get(index);
    let section = section.ok_or(EditError::NotFound(Phrase::new("раздел", "section")))?;
    Ok(source.replace(section.inner.clone(), title))
}

/// Перевод строки. Отступ продолжается, а после `\begin{…}` появляется пара
/// `\end{…}`, если её ещё нет.
pub fn enter(source: &Source, selection: &Selection, line: Range<usize>) -> SourceTransaction {
    let text = source.text();
    let own = &text[line.clone()];
    let indent = &own[..own.len() - own.trim_start_matches([' ', '\t']).len()];
    let head = selection.head;
    let typed = &text[line.start..head.clamp(line.start, line.end)];
    // Внутри отступа достаточно обычного перевода строки.
    let indent = &indent[..indent.len().min(typed.len())];
    let opened = opened(typed.trim_end());
    let is_end = selection.range().is_empty() && text[head..line.end.max(head)].trim().is_empty();
    let Some(name) = opened.filter(|_| is_end) else {
        return source.insert_text(selection, &format!("\n{indent}"));
    };
    let step = if indent.contains('\t') { "\t" } else { "  " };
    let first = format!("\n{indent}{step}");
    if !is_unclosed(text, name) {
        return source.insert_text(selection, &first);
    }
    let edit = source.insert_text(selection, &format!("{first}\n{indent}\\end{{{name}}}"));
    let caret = head + first.replace('\n', source.line_ending().as_str()).len();
    edit.select(Selection::caret(caret))
}

/// Имя окружения, которое открывает конец строки.
fn opened(line: &str) -> Option<&str> {
    let at = line.rfind("\\begin{")?;
    let rest = &line[at + "\\begin{".len()..];
    let end = rest.find('}')?;
    let name = &rest[..end];
    let is_name = |one: char| one.is_alphanumeric() || one == '*';
    let has_end = rest.contains("\\end{");
    let is_comment = line[..at].contains('%');
    (!name.is_empty() && name.chars().all(is_name) && !has_end && !is_comment).then_some(name)
}

fn is_unclosed(text: &str, name: &str) -> bool {
    let count = |command: &str| text.matches(&format!("\\{command}{{{name}}}")).count();
    count("begin") > count("end")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apply(text: &str) -> (String, usize) {
        let head = text.find('|').unwrap();
        let text = text.replace('|', "");
        let source = Source::new(text.clone());
        let line = source.line_range(source.line_of(head)).unwrap();
        let edit = enter(&source, &Selection::caret(head), line);
        let operation = &edit.operations[0];
        let mut output = text;
        output.replace_range(operation.range.clone(), &operation.with);
        (output, edit.selection.unwrap().head)
    }

    #[test]
    fn environment_gets_its_end() {
        let (text, head) = apply("  \\begin{itemize}|\n");
        assert_eq!(text, "  \\begin{itemize}\n    \n  \\end{itemize}\n");
        assert_eq!(&text[head..], "\n  \\end{itemize}\n");
        let (text, _) = apply("\\begin{a}|\nx\\end{a}");
        assert_eq!(text, "\\begin{a}\n  \nx\\end{a}");
        assert_eq!(apply("  слово| ещё").0, "  слово\n   ещё");
    }

    #[test]
    fn title_is_replaced_in_place() {
        let source = Source::new("\\section[к]{Старое}\\label{a}");
        let edit = set_title(&source, 0, "Новое \\LaTeX{}").unwrap();
        assert_eq!(&source.text()[edit.operations[0].range.clone()], "Старое");
        assert!(set_title(&source, 0, "a}").is_err());
        assert!(set_title(&source, 1, "a").is_err());
    }
}
