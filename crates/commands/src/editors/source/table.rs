use super::{Change, CommandError, Edit, Scratch, Source, message};
use ro_i18n::Phrase;
use ro_markdown::{CellAlignment, GfmEdit, GfmTable};

pub(crate) fn accepts(edit: &Edit) -> bool {
    matches!(
        edit,
        Edit::InsertGfmTable { .. }
            | Edit::SetGfmCell { .. }
            | Edit::InsertGfmRow { .. }
            | Edit::DeleteGfmRow { .. }
            | Edit::InsertGfmColumn { .. }
            | Edit::DeleteGfmColumn { .. }
            | Edit::AlignGfmColumn { .. }
    )
}

pub(super) fn apply(
    scratch: &mut Scratch<Source>,
    edit: &Edit,
) -> Result<Vec<Change>, CommandError> {
    let source = scratch.model();
    let tx = if let Edit::InsertGfmTable { at, rows, columns } = edit {
        let line = at
            .parse()
            .ok()
            .and_then(|line| source.line_range(line))
            .ok_or_else(|| CommandError::unknown_address(at))?;
        ro_markdown::insert_table(source, line.end, *rows, *columns)
            .map_err(|error| message(&error))?
    } else {
        let (at, action) = match edit {
            Edit::SetGfmCell {
                at,
                row,
                column,
                text,
            } => (
                at,
                GfmEdit::Cell {
                    row: *row,
                    column: *column,
                    text: text.clone(),
                },
            ),
            Edit::InsertGfmRow { at, row, before } => (
                at,
                GfmEdit::InsertRow {
                    row: *row,
                    before: before.unwrap_or(false),
                },
            ),
            Edit::DeleteGfmRow { at, row } => (at, GfmEdit::DeleteRow { row: *row }),
            Edit::InsertGfmColumn { at, column, before } => (
                at,
                GfmEdit::InsertColumn {
                    column: *column,
                    before: before.unwrap_or(false),
                },
            ),
            Edit::DeleteGfmColumn { at, column } => (at, GfmEdit::DeleteColumn { column: *column }),
            Edit::AlignGfmColumn {
                at,
                column,
                alignment,
            } => {
                let alignment = match alignment.as_str() {
                    "none" => CellAlignment::None,
                    "left" => CellAlignment::Left,
                    "center" => CellAlignment::Center,
                    "right" => CellAlignment::Right,
                    _ => {
                        return Err(message(&Phrase::new(
                            "Неизвестное выравнивание GFM.",
                            "Unknown GFM alignment.",
                        )));
                    }
                };
                (
                    at,
                    GfmEdit::Align {
                        column: *column,
                        alignment,
                    },
                )
            }
            _ => {
                return Err(message(&Phrase::new(
                    "Ожидалась операция таблицы GFM.",
                    "Expected a GFM table operation.",
                )));
            }
        };
        let header = at.parse().map_err(|_| CommandError::unknown_address(at))?;
        let table = GfmTable::find(source, header).map_err(|error| message(&error))?;
        table.edit(action).map_err(|error| message(&error))?
    };
    let mut start = 0;
    let mut line = 1;
    let mut changes = Vec::new();
    for op in tx.operations.iter().rev() {
        line += source.text()[start..op.range.start].matches('\n').count();
        start = op.range.start;
        changes.push(Change {
            at: line.to_string(),
            before: source.text()[op.range.clone()].into(),
            after: op.with.clone(),
            ..Change::default()
        });
    }
    scratch.commit(tx)?;
    Ok(changes)
}
