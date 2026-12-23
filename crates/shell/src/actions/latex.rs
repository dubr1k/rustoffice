//! Действия в исходнике LaTeX. Меняются только нужные команды.

use std::ops::Range;

use ro_i18n::{Language, Localize, Phrase};
use ro_source::{Operation, Selection, Source, SourceSession, SourceTransaction};

use super::{Action, ListKind, TextState, unsuitable};

/// Команды разделов по уровням заголовка.
const LEVELS: [&str; 5] = [
    "section",
    "subsection",
    "subsubsection",
    "paragraph",
    "subparagraph",
];
/// Разделы, которые бывают только в книгах и отчётах. Уровня в списке у них нет.
const HIGHER: [&str; 2] = ["part", "chapter"];

pub(super) fn run(
    session: &mut SourceSession,
    action: &Action,
    language: Language,
) -> Result<(), String> {
    let source = session.model();
    let selection = *session.selection();
    let transaction = match action {
        Action::SelectAll => {
            let head = source.text().len();
            session.select(Selection { anchor: 0, head });
            return Ok(());
        }
        Action::Delete => source.insert_text(&selection, ""),
        Action::Bold => wrap(source, &selection, "textbf"),
        Action::Italic => wrap(source, &selection, "textit"),
        Action::Underline => wrap(source, &selection, "underline"),
        Action::Heading(level) => heading(source, &selection, *level),
        Action::List(kind) => list(source, &selection, *kind),
        _ => return Err(unsuitable(language)),
    };
    let result = session.commit(transaction);
    result.map_err(|error| error.localize(language))
}

pub(super) fn is_available(action: &Action) -> bool {
    matches!(
        action,
        Action::SelectAll
            | Action::Delete
            | Action::Bold
            | Action::Italic
            | Action::Underline
            | Action::Heading(_)
            | Action::List(_)
    )
}

/// Выделение или слово под курсором.
fn chosen(text: &str, selection: &Selection) -> Range<usize> {
    let range = selection.range();
    if !range.is_empty() {
        return range;
    }
    let word = ro_text::word_at(text, range.start);
    match text[word.clone()].chars().all(char::is_alphanumeric) {
        true => word,
        false => range,
    }
}

/// Ставит команду вокруг выделения или слова. Повторный вызов её снимает.
fn wrap(source: &Source, selection: &Selection, name: &str) -> SourceTransaction {
    let text = source.text();
    let range = chosen(text, selection);
    let label = Phrase::new("Разметка", "Markup");
    let open = format!("\\{name}{{");
    let inner = text[range.clone()].to_owned();
    let is_wrapped = is_wrapped(text, &range, &open);
    let (outer, with, start) = match is_wrapped {
        true => (
            range.start - open.len()..range.end + 1,
            inner,
            range.start - open.len(),
        ),
        false => (
            range.clone(),
            format!("{open}{inner}}}"),
            range.start + open.len(),
        ),
    };
    let operation = Operation { range: outer, with };
    SourceTransaction::single(label, operation).select(Selection {
        anchor: start,
        head: start + range.len(),
    })
}

fn is_wrapped(text: &str, range: &Range<usize>, open: &str) -> bool {
    text[..range.start].ends_with(open) && text[range.end..].starts_with('}')
}

/// Строки, которых касается выделение, без последнего перевода строки.
fn lines(source: &Source, selection: &Selection) -> Range<usize> {
    let range = selection.range();
    let text = source.text();
    let start = text[..range.start].rfind('\n').map_or(0, |at| at + 1);
    let end = text[range.end..].find('\n');
    let end = end.map_or(text.len(), |at| range.end + at);
    let body = text[start..end.max(start)].trim_end_matches('\r');
    start..start + body.len()
}

/// Команда раздела в этой строке: её место, имя и название.
fn section(source: &Source, line: &Range<usize>) -> Option<(Range<usize>, String, Range<usize>)> {
    let own = &source.text()[line.clone()];
    let indent = own.len() - own.trim_start().len();
    let found = ro_latex::contents(own).sections.into_iter().next()?;
    if found.range.start != indent {
        return None;
    }
    let shift = |range: Range<usize>| line.start + range.start..line.start + range.end;
    let name = own[indent + 1..].split(['{', '[', '*', ' ']).next()?;
    let name = name.to_owned();
    Some((shift(found.range), name, shift(found.inner)))
}

/// Превращает строку в раздел или обратно в текст.
fn heading(source: &Source, selection: &Selection, level: u8) -> SourceTransaction {
    let line = lines(source, selection);
    let text = source.text();
    let (range, title) = match section(source, &line) {
        Some((range, _, inner)) => (range, text[inner].to_owned()),
        None => {
            let own = &text[line.clone()];
            let start = line.start + own.len() - own.trim_start().len();
            (
                start..line.start + own.trim_end().len().max(start - line.start),
                String::new(),
            )
        }
    };
    let title = match title.is_empty() {
        true => text[range.clone()].to_owned(),
        false => title,
    };
    let (with, caret) = match level.checked_sub(1) {
        None => {
            let caret = title.len();
            (title, caret)
        }
        Some(level) => {
            let name = LEVELS[usize::from(level).min(LEVELS.len() - 1)];
            let caret = name.len() + 2 + title.len();
            (format!("\\{name}{{{title}}}"), caret)
        }
    };
    let caret = range.start + caret;
    let operation = Operation { range, with };
    SourceTransaction::single(Phrase::new("Заголовок", "Heading"), operation)
        .select(Selection::caret(caret))
}

/// Окружение списка вокруг строк.
fn list(source: &Source, selection: &Selection, kind: ListKind) -> SourceTransaction {
    let range = lines(source, selection);
    let ending = source.line_ending().as_str();
    let rows = source.text()[range.clone()].split('\n').map(|line| {
        let line = line.trim_end_matches('\r');
        let is_edge = [
            "\\begin{itemize}",
            "\\end{itemize}",
            "\\begin{enumerate}",
            "\\end{enumerate}",
        ]
        .contains(&line.trim());
        (!is_edge).then(|| {
            let body = line.trim_start();
            body.strip_prefix("\\item").map_or(body, str::trim_start)
        })
    });
    let rows: Vec<&str> = rows.flatten().collect();
    let name = match kind {
        ListKind::None => None,
        ListKind::Bullets => Some("itemize"),
        ListKind::Numbers => Some("enumerate"),
    };
    let with = match name {
        None => rows.join(ending),
        Some(name) => {
            let mut output = format!("\\begin{{{name}}}{ending}");
            for row in rows {
                output.push_str(&format!("  \\item {row}{ending}"));
            }
            output + &format!("\\end{{{name}}}")
        }
    };
    let tail = name.map_or(0, |name| ending.len() + "\\end{}".len() + name.len());
    let caret = range.start + with.len() - tail;
    let operation = Operation { range, with };
    SourceTransaction::single(Phrase::new("Список", "List"), operation)
        .select(Selection::caret(caret))
}

pub(super) fn state(session: &SourceSession) -> TextState {
    let (source, selection) = (session.model(), session.selection());
    let text = source.text();
    let range = chosen(text, selection);
    let line = lines(source, selection);
    let heading = section(source, &line).map_or(0, |(_, name, _)| {
        let level = LEVELS.iter().position(|own| *own == name);
        let is_higher = HIGHER.contains(&name.as_str());
        level.map_or(u8::from(is_higher), |level| level as u8 + 1)
    });
    TextState {
        bold: is_wrapped(text, &range, "\\textbf{"),
        italic: is_wrapped(text, &range, "\\textit{"),
        underline: is_wrapped(text, &range, "\\underline{"),
        heading,
        list: around(text, line.start),
        ..TextState::default()
    }
}

/// Список, внутри которого стоит строка. Дальше этого числа строк вверх он не
/// ищется: состояние кнопок не стоит долгого просмотра.
fn around(text: &str, at: usize) -> ListKind {
    const LINES: usize = 60;
    let mut depth = 0;
    for line in text[..at].lines().rev().take(LINES) {
        let line = line.trim();
        for (name, kind) in [
            ("itemize", ListKind::Bullets),
            ("enumerate", ListKind::Numbers),
        ] {
            if line.starts_with(&format!("\\end{{{name}}}")) {
                depth += 1;
            } else if line.starts_with(&format!("\\begin{{{name}}}")) {
                if depth == 0 {
                    return kind;
                }
                depth -= 1;
            }
        }
    }
    ListKind::None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run_on(text: &str, action: &Action) -> (String, String) {
        let start = text.find('<').unwrap();
        let end = text.rfind('>').unwrap() - 1;
        let source = Source::new(text.replace(['<', '>'], ""));
        let mut session = SourceSession::new(source);
        session.select(Selection {
            anchor: start,
            head: end,
        });
        run(&mut session, action, Language::Russian).unwrap();
        let text = session.model().text().to_owned();
        let chosen = text[session.selection().range()].to_owned();
        (text, chosen)
    }

    #[test]
    fn commands_are_put_and_removed() {
        let (text, chosen) = run_on("a <b> c", &Action::Bold);
        assert_eq!((text.as_str(), chosen.as_str()), ("a \\textbf{b} c", "b"));
        assert_eq!(run_on("a \\textbf{<b>} c", &Action::Bold).0, "a b c");
        let heading = run_on("\\section{Те<>ма} x", &Action::Heading(2)).0;
        assert_eq!(heading, "\\subsection{Тема} x");
        assert_eq!(run_on("Те<>ма", &Action::Heading(1)).0, "\\section{Тема}");
        let list = run_on("<a\nb>", &Action::List(ListKind::Bullets)).0;
        assert_eq!(
            list,
            "\\begin{itemize}\n  \\item a\n  \\item b\n\\end{itemize}"
        );
    }
}
