//! Сопоставление с исходником и контроль повторного чтения. Два объекта
//! могут ссылаться на один текст, поэтому сверяем также соседние фигуры.

use ro_slides::{Presentation, Shape, Table};

use super::{lines, support};
use crate::file::File;
use crate::keynote;

pub fn saved(
    file: &File,
    original: &Presentation,
    before: &Presentation,
    after: &Presentation,
) -> bool {
    let Ok((read, _, _)) = keynote::read(file) else {
        return false;
    };
    if support::deck(original, &read).is_err()
        || read.show_options.loops != after.show_options.loops
        || original.slides.len() != read.slides.len()
    {
        return false;
    }
    original
        .slides
        .iter()
        .zip(&read.slides)
        .zip(before.slides.iter().zip(&after.slides))
        .all(|((source, result), (old, new))| {
            let notes = if old.notes == new.notes {
                &source.notes
            } else {
                &new.notes
            };
            source.id == result.id
                && support::slide(source, result).is_ok()
                && result.hidden == new.hidden
                && *notes == result.notes
                && shapes(&source.shapes, &result.shapes, &old.shapes, &new.shapes)
        })
}

fn shapes(source: &[Shape], read: &[Shape], before: &[Shape], after: &[Shape]) -> bool {
    if source.len() != read.len() || before.len() != source.len() || before.len() != after.len() {
        return false;
    }
    for ((source, read), (old, new)) in source.iter().zip(read).zip(before.iter().zip(after)) {
        let text = |own: &Shape| own.text.as_deref().map(lines);
        let expected = if text(old) == text(new) {
            text(source)
        } else {
            text(new)
        };
        if source.id != read.id || expected != text(read) {
            return false;
        }
        // Одна координата одинарной точности может округлиться на несколько EMU.
        let near = |source: i64, read: i64, old: i64, new: i64| {
            if old == new {
                source == read
            } else {
                source != read && read.abs_diff(new) <= 8
            }
        };
        if !near(source.frame.x, read.frame.x, old.frame.x, new.frame.x)
            || !near(source.frame.y, read.frame.y, old.frame.y, new.frame.y)
        {
            return false;
        }
        match (&source.group, &read.group, &old.group, &new.group) {
            (None, None, None, None) => {}
            (Some(source), Some(read), Some(old), Some(new)) => {
                if !shapes(&source.shapes, &read.shapes, &old.shapes, &new.shapes) {
                    return false;
                }
            }
            _ => return false,
        }
        match (&source.table, &read.table, &old.table, &new.table) {
            (None, None, None, None) => {}
            (Some(source), Some(read), Some(old), Some(new)) => {
                if !table(source, read, old, new) {
                    return false;
                }
            }
            _ => return false,
        }
    }
    true
}

fn table(source: &Table, read: &Table, old: &Table, new: &Table) -> bool {
    if source.rows.len() != read.rows.len()
        || source.rows.len() != old.rows.len()
        || old.rows.len() != new.rows.len()
    {
        return false;
    }
    for ((source, read), (old, new)) in source
        .rows
        .iter()
        .zip(&read.rows)
        .zip(old.rows.iter().zip(&new.rows))
    {
        if source.cells.len() != read.cells.len()
            || source.cells.len() != old.cells.len()
            || old.cells.len() != new.cells.len()
        {
            return false;
        }
        for ((source, read), (old, new)) in source
            .cells
            .iter()
            .zip(&read.cells)
            .zip(old.cells.iter().zip(&new.cells))
        {
            // Отредактированные числа и даты сверяются по значению в Edits,
            // а незатронутые ячейки должны остаться в точности прежними.
            if source != read && lines(&old.text) == lines(&new.text) {
                return false;
            }
        }
    }
    true
}
