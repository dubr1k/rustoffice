use super::{MAX_BYTES, MAX_CELLS, invalid};
use crate::{EditError, MarkdownTransaction, Operation, Selection, Source, Syntax};
use ro_i18n::Phrase;

/// Строки включают заголовок. Вставка не заменяет выделенный текст.
pub fn insert_table(
    source: &Source,
    at: usize,
    rows: usize,
    columns: usize,
) -> Result<MarkdownTransaction, EditError> {
    let text = source.text();
    if source.syntax() != Syntax::Markdown
        || !text.is_char_boundary(at)
        || rows == 0
        || columns == 0
        || rows.saturating_add(1).saturating_mul(columns) > MAX_CELLS
    {
        return Err(invalid());
    }
    let at = if at == 0 && text.starts_with('\u{feff}') {
        '\u{feff}'.len_utf8()
    } else {
        at
    };
    let (left, right) = text.split_at(at);
    let eol = source.line_ending().as_str();
    let mut with = String::new();
    let before = left.trim_start_matches('\u{feff}');
    if !before.is_empty() && !before.ends_with(&eol.repeat(2)) {
        if !before.ends_with(eol) {
            with.push_str(eol);
        }
        with.push_str(eol);
    }
    let anchor = at + with.len() + 2;
    with.push('|');
    for n in 1..=columns {
        with.push_str(&format!(" {n} |"));
    }
    with.push_str(eol);
    with.push('|');
    with.push_str(&" --- |".repeat(columns));
    let row = format!("{eol}|{}", "   |".repeat(columns));
    with.push_str(&row.repeat(rows - 1));
    if !right.starts_with(&eol.repeat(2)) {
        with.push_str(eol);
        if !right.is_empty() && !right.starts_with(eol) {
            with.push_str(eol);
        }
    }
    if with.len() > MAX_BYTES {
        return Err(invalid());
    }
    let op = Operation {
        range: at..at,
        with,
    };
    Ok(
        MarkdownTransaction::single(Phrase::new("Вставка таблицы", "Insert table"), op).select(
            Selection {
                anchor,
                head: anchor + 1,
            },
        ),
    )
}
