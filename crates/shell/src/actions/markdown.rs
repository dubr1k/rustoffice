//! Действия в исходнике Markdown. Меняются только нужные знаки разметки.

use std::ops::Range;

use ro_i18n::{Language, Localize, Phrase};
use ro_markdown::{BlockKind, MarkdownSession, MarkdownTransaction, Operation, Selection, Source};

use super::{Action, ListKind, TextState, unsuitable};

pub(super) fn run(
    session: &mut MarkdownSession,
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
        _ if matches!(source.syntax(), ro_markdown::Syntax::Code(_)) => {
            return Err(unsuitable(language));
        }
        Action::Bold => wrap(source, &selection, "**"),
        Action::Italic => wrap(source, &selection, "*"),
        Action::Underline => wrap(source, &selection, "<u>"),
        Action::Layout(ro_writer::LayoutEdit::InsertTable(rows, cols)) => {
            ro_markdown::insert_table(
                source,
                selection.range().end,
                *rows as usize,
                *cols as usize,
            )
            .map_err(|error| error.localize(language))?
        }
        Action::Strike => wrap(source, &selection, "~~"),
        Action::Heading(level) => heading(source, &selection, *level),
        Action::List(kind) => list(source, &selection, *kind),
        Action::ToggleTask => {
            let (index, done) =
                task_at(source, selection.head).ok_or_else(|| unsuitable(language))?;
            let found = ro_markdown::set_task(source, index, !done);
            found.map_err(|error| error.localize(language))?
        }
        _ => return Err(unsuitable(language)),
    };
    let result = session.commit(transaction);
    result.map_err(|error| error.localize(language))
}

pub(super) fn paste(
    session: &mut MarkdownSession,
    text: &str,
    language: Language,
) -> Result<(), String> {
    let transaction = session.model().insert_text(session.selection(), text);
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
            | Action::Layout(ro_writer::LayoutEdit::InsertTable(..))
            | Action::Strike
            | Action::Heading(_)
            | Action::List(_)
            | Action::ToggleTask
    )
}

/// Ставит знаки вокруг выделения или слова. Повторный вызов их снимает.
fn wrap(source: &Source, selection: &Selection, mark: &str) -> MarkdownTransaction {
    let text = source.text();
    let mut range = selection.range();
    if range.is_empty() {
        range = ro_text::word_at(text, range.start);
        if text[range.clone()].trim().is_empty() {
            range = selection.head..selection.head;
        }
    }
    let size = mark.len();
    let close = closing(mark);
    let label = Phrase::new("Разметка", "Markup");
    if is_wrapped(text, &range, mark) {
        let outer = range.start - size..range.end + close.len();
        let inner = text[range.clone()].to_owned();
        let operation = Operation {
            range: outer.clone(),
            with: inner,
        };
        return MarkdownTransaction::single(label, operation).select(Selection {
            anchor: outer.start,
            head: outer.start + range.len(),
        });
    }
    let with = format!("{mark}{}{close}", &text[range.clone()]);
    let inner = range.start + size..range.end + size;
    MarkdownTransaction::single(label, Operation { range, with }).select(Selection {
        anchor: inner.start,
        head: inner.end,
    })
}

fn closing(mark: &str) -> &str {
    if mark == "<u>" { "</u>" } else { mark }
}

fn is_wrapped(text: &str, range: &Range<usize>, mark: &str) -> bool {
    let (head, tail) = (&text[..range.start], &text[range.end..]);
    // Одиночная звёздочка внутри двойной означает полужирный, а не курсив.
    let is_longer =
        mark == "*" && head.ends_with("**") && !head.ends_with("***") && tail.starts_with("**");
    head.ends_with(mark) && tail.starts_with(closing(mark)) && !is_longer
}

/// Строки, которых касается выделение.
fn lines(source: &Source, selection: &Selection) -> Range<usize> {
    let range = selection.range();
    let text = source.text();
    let start = text[..range.start].rfind('\n').map_or(0, |at| at + 1);
    let end = text[range.end..].find('\n');
    let end = end.map_or(text.len(), |at| range.end + at);
    start..end.max(start)
}

fn heading(source: &Source, selection: &Selection, level: u8) -> MarkdownTransaction {
    let range = lines(source, selection);
    let line = &source.text()[range.clone()];
    let first = line.split('\n').next().unwrap_or_default();
    let indent = first.len() - first.trim_start_matches(' ').len();
    let marks = first[indent..].len() - first[indent..].trim_start_matches('#').len();
    let rest = &first[indent + marks..];
    let is_heading = marks > 0 && marks <= 6 && (rest.is_empty() || rest.starts_with([' ', '\t']));
    let old = match is_heading {
        true => indent + marks + (rest.len() - rest.trim_start().len()),
        false => indent,
    };
    let with = match level {
        0 => String::new(),
        level => format!("{} ", "#".repeat(usize::from(level.min(6)))),
    };
    let start = range.start + indent;
    let caret = (selection.head + with.len()).saturating_sub(old - indent);
    let operation = Operation {
        range: start..range.start + old,
        with,
    };
    MarkdownTransaction::single(Phrase::new("Заголовок", "Heading"), operation)
        .select(Selection::caret(caret.max(range.start)))
}

fn list(source: &Source, selection: &Selection, kind: ListKind) -> MarkdownTransaction {
    let range = lines(source, selection);
    let mut number = 0;
    let rows = source.text()[range.clone()].split('\n').map(|line| {
        let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
        let body = &line[indent + marker(&line[indent..])..];
        if body.trim().is_empty() && kind != ListKind::None {
            return line.to_owned();
        }
        number += 1;
        let mark = match kind {
            ListKind::None => String::new(),
            ListKind::Bullets => "- ".to_owned(),
            ListKind::Numbers => format!("{number}. "),
        };
        format!("{}{mark}{body}", &line[..indent])
    });
    let with = rows.collect::<Vec<_>>().join("\n");
    let end = range.start + with.trim_end_matches('\r').len();
    let operation = Operation { range, with };
    MarkdownTransaction::single(Phrase::new("Список", "List"), operation)
        .select(Selection::caret(end))
}

/// Длина знака списка в начале строки.
fn marker(line: &str) -> usize {
    if line.starts_with("- ") || line.starts_with("* ") || line.starts_with("+ ") {
        return 2;
    }
    let digits = line.len() - line.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let is_number = digits > 0
        && digits <= 9
        && (line[digits..].starts_with(". ") || line[digits..].starts_with(") "));
    if is_number { digits + 2 } else { 0 }
}

fn task_at(source: &Source, offset: usize) -> Option<(usize, bool)> {
    let tasks = ro_markdown::tasks(source);
    let text = source.text();
    let found = tasks.iter().enumerate().rev().find(|(_, task)| {
        // Задача занимает свою первую строку, вложенные идут отдельно.
        let start = text[..task.range.start].rfind('\n').map_or(0, |at| at + 1);
        let end = text[task.range.start..].find('\n');
        let end = end.map_or(text.len(), |at| task.range.start + at);
        (start..=end).contains(&offset)
    })?;
    match found.1.kind {
        BlockKind::Item(Some((done, _))) => Some((found.0, done)),
        _ => None,
    }
}

pub(super) fn state(session: &MarkdownSession) -> TextState {
    let (source, selection) = (session.model(), session.selection());
    let text = source.text();
    let mut range = selection.range();
    if range.is_empty() {
        range = ro_text::word_at(text, range.start);
    }
    let line = &text[lines(source, selection)];
    let body = line.trim_start();
    let marks = body.len() - body.trim_start_matches('#').len();
    let is_heading = (1..=6).contains(&marks) && body[marks..].starts_with([' ', '\r', '\n']);
    TextState {
        bold: is_wrapped(text, &range, "**"),
        italic: is_wrapped(text, &range, "*"),
        underline: is_wrapped(text, &range, "<u>"),
        strike: is_wrapped(text, &range, "~~"),
        heading: if is_heading { marks as u8 } else { 0 },
        list: match marker(body) {
            0 => ListKind::None,
            _ if body.starts_with(|c: char| c.is_ascii_digit()) => ListKind::Numbers,
            _ => ListKind::Bullets,
        },
        ..TextState::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn underline_keeps_selection_through_toggle_and_undo() {
        let mut session = MarkdownSession::new(Source::new("До слово после"));
        let start = "До ".len();
        session.select(Selection {
            anchor: start,
            head: start + "слово".len(),
        });
        run(&mut session, &Action::Underline, Language::Russian).unwrap();
        assert_eq!(session.model().text(), "До <u>слово</u> после");
        assert!(state(&session).underline);
        run(&mut session, &Action::Underline, Language::Russian).unwrap();
        assert_eq!(session.model().text(), "До слово после");
        assert!(session.undo());
        assert_eq!(
            &session.model().text()[session.selection().range()],
            "слово"
        );
    }
}
