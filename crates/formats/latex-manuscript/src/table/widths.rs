//! Ширина столбцов: по содержимому, по описанию или по остатку строки.

use ro_manuscript::{Block, Break, Piece};

use super::columns::Column;
use crate::formula::measure;
use crate::measure::twips;

/// Уже этого столбец не сжимается, в двадцатых долях пункта.
const LEAST: i32 = 300;

/// Примерная ширина знака в долях кегля.
fn letter(symbol: char) -> f64 {
    match symbol {
        ' ' | '\u{A0}' | '\u{202F}' | '\u{2009}' => 0.28,
        '\u{2003}' => 1.0,
        '.' | ',' | ';' | ':' | '\'' | '|' | '!' | '(' | ')' | '[' | ']' | 'i' | 'j' | 'l'
        | 't' | 'f' | 'r' => 0.34,
        'm' | 'w' | 'M' | 'W' | 'ш' | 'щ' | 'ж' | 'ю' | 'м' | 'ф' | 'ы' | 'Ш' | 'Щ' | 'Ж' | 'Ю'
        | 'М' | 'Ф' | 'Ы' | '—' | '%' => 0.85,
        symbol if symbol.is_ascii_digit() => 0.5,
        symbol if symbol >= '\u{2E80}' => 1.0,
        symbol if symbol.is_uppercase() => 0.72,
        _ => 0.52,
    }
}

/// Самая длинная строка содержимого без переносов.
pub(crate) fn natural(blocks: &[Block], em: f64) -> i32 {
    let widths = blocks.iter().map(|block| match block {
        Block::Paragraph(paragraph) => {
            let mut lines = vec![0.0];
            pieces(&paragraph.pieces, em, &mut lines);
            let widest = lines.into_iter().fold(0.0, f64::max);
            twips(widest * 1.05) + paragraph.look.start.unwrap_or(0)
        }
        Block::Table(table) => table.widths.iter().sum(),
    });
    widths.max().unwrap_or(0)
}

fn pieces(own: &[Piece], em: f64, lines: &mut Vec<f64>) {
    for piece in own {
        let width = match piece {
            Piece::Text(text, look) => {
                let em = look.half_points.map_or(em, |own| f64::from(own) / 2.0);
                let bold = if look.bold == Some(true) { 1.08 } else { 1.0 };
                text.chars().map(letter).sum::<f64>() * em * bold
            }
            Piece::Break(Break::Line) => {
                lines.push(0.0);
                continue;
            }
            Piece::Picture(picture) => crate::measure::points(picture.width),
            Piece::Equation(equation, _) => f64::from(measure(equation)) * em * 0.55,
            Piece::Field(_, inner) | Piece::Link(_, inner) => {
                pieces(inner, em, lines);
                continue;
            }
            Piece::Note(..) => em * 0.4,
            _ => continue,
        };
        if let Some(line) = lines.last_mut() {
            *line += width;
        }
    }
}

/// Раздаёт столбцам место. `natural` — ширина содержимого вместе с полями,
/// `whole` — ширина всей таблицы, если её задал документ.
pub(super) fn share(
    columns: &[Column],
    natural: &[i32],
    padding: i32,
    room: i32,
    whole: Option<i32>,
) -> Vec<i32> {
    let own = |(column, natural): (&Column, &i32)| match column.width {
        Some(width) => width + padding,
        None => (*natural).max(LEAST),
    };
    let mut widths: Vec<i32> = columns.iter().zip(natural).map(own).collect();
    let is_stretched = columns.iter().any(|own| own.is_stretched);
    let limit = whole.unwrap_or(room);
    if is_stretched {
        let fixed: i32 = columns
            .iter()
            .zip(&widths)
            .filter(|(column, _)| !column.is_stretched)
            .map(|(_, width)| width)
            .sum();
        let count = columns.iter().filter(|own| own.is_stretched).count() as i32;
        let part = ((limit - fixed) / count.max(1)).max(LEAST);
        for (column, width) in columns.iter().zip(&mut widths) {
            if column.is_stretched {
                *width = part;
            }
        }
    }
    let total: i32 = widths.iter().sum();
    let is_wide = total > limit;
    let is_narrow = whole.is_some() && total < limit;
    if total > 0 && (is_wide || is_narrow) {
        // Столбцы с заданной шириной сжимаются последними.
        let is_free = |column: &Column| column.width.is_none();
        let free: i32 = columns
            .iter()
            .zip(&widths)
            .filter(|(column, _)| is_free(column))
            .map(|(_, width)| width)
            .sum();
        let rest = limit - (total - free);
        let can_fit = free > 0 && rest >= free / 3;
        for (column, width) in columns.iter().zip(&mut widths) {
            let part = |of: i32, to: i32| {
                let share = f64::from(*width) / f64::from(of) * f64::from(to);
                share as i32
            };
            *width = match (can_fit, is_free(column)) {
                (true, true) => part(free, rest),
                (true, false) => *width,
                (false, _) if is_wide => part(total, limit),
                (false, _) => *width,
            };
            *width = (*width).max(100);
        }
    }
    widths
}

#[cfg(test)]
mod tests {
    use super::*;

    fn column(width: Option<i32>, is_stretched: bool) -> Column {
        Column {
            width,
            is_stretched,
            ..Column::default()
        }
    }

    #[test]
    fn stretched_columns_take_the_rest() {
        let columns = [column(None, false), column(None, true), column(None, true)];
        let widths = share(&columns, &[1000, 50, 5000], 0, 9000, Some(9000));
        assert_eq!(widths, [1000, 4000, 4000]);
    }

    #[test]
    fn wide_tables_shrink_to_the_line() {
        let columns = [column(Some(1000), false), column(None, false)];
        let widths = share(&columns, &[0, 9000], 0, 6000, None);
        assert_eq!(widths, [1000, 5000]);
        let columns = [column(None, false), column(None, false)];
        assert_eq!(share(&columns, &[400, 800], 0, 6000, None), [400, 800]);
    }
}
