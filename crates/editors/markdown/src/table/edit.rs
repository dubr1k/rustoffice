use super::*;
use crate::{CellAlignment, MarkdownTransaction, Operation, Selection};

/// Номера с единицы. Первая строка — заголовок, вторая — данные.
pub enum GfmEdit {
    Cell {
        row: usize,
        column: usize,
        text: String,
    },
    InsertRow {
        row: usize,
        before: bool,
    },
    DeleteRow {
        row: usize,
    },
    InsertColumn {
        column: usize,
        before: bool,
    },
    DeleteColumn {
        column: usize,
    },
    Align {
        column: usize,
        alignment: CellAlignment,
    },
}

fn escape(text: &str) -> Result<String, EditError> {
    if text.contains(['\n', '\r']) || text.len() > MAX_BYTES {
        return Err(EditError::InvalidText(Phrase::new(
            "Ячейка занимает одну строку до 512 КиБ.",
            "A cell takes one line up to 512 KiB.",
        )));
    }
    let mut result = String::new();
    let mut escaped = false;
    for c in text.chars() {
        if c == '|' && !escaped {
            result.push('\\');
        }
        escaped = c == '\\' && !escaped;
        result.push(c);
    }
    Ok(result)
}

fn change(range: Range<usize>, with: impl Into<String>) -> Operation {
    Operation {
        range,
        with: with.into(),
    }
}

impl GfmTable<'_> {
    pub fn edit(&self, action: GfmEdit) -> Result<MarkdownTransaction, EditError> {
        use GfmEdit::*;
        let mut operations = Vec::new();
        let (mut width, mut height) = (self.width, self.rows.len());
        match action {
            Cell { row, column, text } => {
                let i = self.row(row)?;
                let j = checked(column, width)?;
                let inner = self.inner(i, j);
                let mut value = escape(&text)?;
                let raw = &self.rows[i].cells[j];
                if inner.end == raw.end
                    && self.text[inner.end..].starts_with('|')
                    && (value.len() - value.trim_end_matches('\\').len()) % 2 == 1
                {
                    value.push(' ');
                }
                if value.is_empty() {
                    if j == 0 && raw.start == self.rows[i].range.start {
                        value.insert(0, '|');
                    }
                    if j + 1 == width && raw.end == self.rows[i].range.end {
                        value.push('|');
                    }
                }
                operations.push(change(inner, value));
            }
            Align { column, alignment } => {
                let inner = self.inner(1, checked(column, width)?);
                let dashes = self.text[inner.clone()].trim_matches(':');
                let marker = match alignment {
                    CellAlignment::None => dashes.to_string(),
                    CellAlignment::Left => format!(":{dashes}"),
                    CellAlignment::Center => format!(":{dashes}:"),
                    CellAlignment::Right => format!("{dashes}:"),
                };
                operations.push(change(inner, marker));
            }
            InsertRow { row, before } => {
                let index = self.row(row)?;
                if before && index == 0 {
                    return Err(header_error());
                }
                let prev = if before { index - 1 } else { index.max(1) };
                let at = self.rows[prev].range.end;
                let newline = if self.text[at..].starts_with("\r\n")
                    || (at == self.text.len()
                        && self.text[self.rows[0].range.end..].starts_with("\r\n"))
                {
                    "\r\n"
                } else {
                    "\n"
                };
                operations.push(change(
                    at..at,
                    format!("{newline}|{}", "   |".repeat(width)),
                ));
                height += 1;
            }
            DeleteRow { row } => {
                let i = self.row(row)?;
                if i == 0 {
                    return Err(header_error());
                }
                let range = self.rows[i].range.clone();
                let next = &self.text[range.end..];
                let cut = if next.starts_with("\r\n") {
                    range.start..range.end + 2
                } else if next.starts_with('\n') {
                    range.start..range.end + 1
                } else {
                    self.rows[i - 1].range.end..range.end
                };
                operations.push(change(cut, ""));
                height -= 1;
            }
            InsertColumn { column, before } => {
                let place = checked(column, width)? + usize::from(!before);
                for (i, row) in self.rows.iter().enumerate() {
                    let new = if i == 1 { "---" } else { "   " };
                    let (at, with) = if place == width {
                        let at = row.cells[width - 1].end;
                        let edge = if at == row.range.end { "|" } else { "" };
                        (at, format!("|{new}{edge}"))
                    } else {
                        let at = row.cells[place].start;
                        let edge = if at == row.range.start { "|" } else { "" };
                        (at, format!("{edge}{new}|"))
                    };
                    operations.push(change(at..at, with));
                }
                width += 1;
            }
            DeleteColumn { column } => {
                let j = checked(column, width)?;
                if width == 1 {
                    return Err(EditError::InvalidText(Phrase::new(
                        "Нельзя удалить последний столбец.",
                        "Cannot delete the last column.",
                    )));
                }
                for row in &self.rows {
                    let range = &row.cells[j];
                    let cut = if j + 1 < width {
                        range.start..range.end + 1
                    } else {
                        range.start - 1..range.end
                    };
                    let bare = width == 2
                        && row.cells[0].start == row.range.start
                        && row.cells[1].end == row.range.end;
                    operations.push(change(cut, if bare { "|" } else { "" }));
                }
                width -= 1;
            }
        }
        // Смещения всех замен заданы в исходном тексте. Проверяем локальный
        // результат до передачи в историю, включая неоднозначные крайние ячейки.
        self.validate(&operations, width, height)?;
        let caret = operations[0].range.start + operations[0].with.len();
        operations.reverse();
        Ok(MarkdownTransaction::new(
            Phrase::new("Правка таблицы GFM", "Edit GFM table"),
            operations,
        )
        .select(Selection::caret(caret)))
    }

    fn validate(
        &self,
        operations: &[Operation],
        width: usize,
        height: usize,
    ) -> Result<(), EditError> {
        let mut candidate = String::new();
        let mut at = self.range.start;
        for op in operations {
            candidate.push_str(&self.text[at..op.range.start]);
            candidate.push_str(&op.with);
            at = op.range.end;
        }
        if at < self.range.end {
            candidate.push_str(&self.text[at..self.range.end]);
        }
        if candidate.len() > MAX_BYTES || height * width > MAX_CELLS {
            return Err(invalid());
        }
        let Some((Event::Start(Tag::Table(cols)), range)) = Parser::new_ext(&candidate, options())
            .into_offset_iter()
            .next()
        else {
            return Err(invalid());
        };
        if cols.len() != width || !candidate[range.end..].trim().is_empty() {
            return Err(invalid());
        }
        let result = GfmTable::parse(&candidate, range, width)?;
        if result.rows.len() != height {
            return Err(invalid());
        }
        Ok(())
    }
}

fn header_error() -> EditError {
    EditError::InvalidText(Phrase::new(
        "Заголовок должен остаться первой строкой.",
        "The header must remain the first row.",
    ))
}
