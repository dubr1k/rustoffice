//! Таблица фрагмента в документе.

use ro_excerpt::{Kind, Paragraph, Placed, Table};
use ro_writer::{EditError, Position, Selection};

use super::paste::{Paste, line};

/// Вставляет таблицу и ставит курсор под неё. `false` — она не помещается.
pub(super) fn insert(paste: &mut Paste, table: &Table) -> Result<bool, EditError> {
    let (cells, rows, columns) = table.grid();
    if cells.is_empty() {
        return Ok(true);
    }
    let mut values = vec![vec![String::new(); columns]; rows];
    let mut own: Vec<Vec<Option<Placed<'_>>>> = vec![vec![None; columns]; rows];
    for placed in cells {
        let lines: Vec<String> = placed.cell.paragraphs.iter().map(line).collect();
        values[placed.row][placed.column] = lines.join("\n");
        own[placed.row][placed.column] = Some(placed);
    }
    let selection = *paste.steps.selection();
    let place = paste.steps.model().paragraph(selection.head.paragraph)?;
    let place = place.place;
    let model = paste.steps.model();
    let Ok(edit) = model.insert_table(&selection, rows as u32, columns as u32, &values) else {
        return Ok(false);
    };
    paste.steps.run(edit)?;

    // Курсор стоит в первой ячейке, абзацы ячеек идут подряд.
    let document = paste.steps.model();
    let first = document.index_of(paste.caret().paragraph)?;
    let paragraphs = &document.paragraphs()[first..];
    let number = match paragraphs[0].place {
        ro_writer::Place::Cell { table, .. } => table as usize,
        ro_writer::Place::Body => return Err(EditError::InvalidFragment),
    };
    let below = paragraphs.iter().find(|own| own.place == place);
    let below = below.ok_or(EditError::InvalidFragment)?.id;
    let mut ids = paragraphs.iter().map(|own| own.id);
    let blank = Paragraph::default();
    let mut texts = Vec::new();
    for placed in own.iter().flatten() {
        let paragraphs = placed.map_or(&[][..], |placed| &placed.cell.paragraphs);
        let is_heading = placed.is_some_and(|placed| placed.cell.is_heading);
        // И у пустой ячейки есть свой абзац.
        for at in 0..paragraphs.len().max(1) {
            let id = ids.next().ok_or(EditError::InvalidFragment)?;
            texts.push((paragraphs.get(at).unwrap_or(&blank), id, is_heading));
        }
    }
    let mut operations = Vec::new();
    for (text, id, is_heading) in &texts {
        paste.shape(*id, text, false, &mut operations);
        let at = Position::new(*id, 0);
        match is_heading {
            true => paste.dress(at, &bold(text), text.kind, &mut operations)?,
            false => paste.dress(at, text, text.kind, &mut operations)?,
        }
    }
    paste.steps.apply(operations)?;
    paste.lists(texts.iter().map(|(text, id, _)| (*text, *id)))?;

    let is_heading = |row: &Vec<Option<Placed<'_>>>| {
        let mut cells = row.iter().flatten().peekable();
        cells.peek().is_some() && cells.all(|placed| placed.cell.is_heading)
    };
    let headings = own.iter().take_while(|row| is_heading(row)).count();
    // Повторяется шапка, а не вся таблица.
    if headings > 0 && headings < rows {
        let edit = paste
            .steps
            .model()
            .set_heading_rows(number, headings as u32);
        paste.steps.run(edit?)?;
    }
    for placed in own.iter().flatten().flatten() {
        let (width, height) = (placed.cell.columns.max(1), placed.cell.rows.max(1));
        let from = (placed.row as u32, placed.column as u32);
        let to = (
            (from.0 + (height - 1).min(rows as u32)).min(rows as u32 - 1),
            (from.1 + (width - 1).min(columns as u32)).min(columns as u32 - 1),
        );
        if from != to {
            let edit = paste.steps.model().merge_cells(number, from, to)?;
            paste.steps.run(edit)?;
        }
    }
    let under = Selection::caret(Position::new(below, 0));
    paste.steps.select(under);
    Ok(true)
}

fn bold(text: &Paragraph) -> Paragraph {
    let mut output = text.clone();
    if !matches!(text.kind, Kind::Heading(_)) {
        for piece in &mut output.pieces {
            if let ro_excerpt::Piece::Text(_, look) = piece {
                look.bold = true;
            }
        }
    }
    output
}
