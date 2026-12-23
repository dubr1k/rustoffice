//! Области листа и формулы, отсчитанные от их угла.

use ro_calc::syntax::{Expr, RefStyle, parse};
use ro_calc::{Cell, Range};
use ro_codecs::bytes::Put;
use ro_i18n::Language;
use ro_ptg::Kind;

use super::names::Links;

/// Больше областей у одного правила файл не хранит.
pub const MAX_AREAS: usize = 1026;

pub fn put(range: &Range, output: &mut Vec<u8>) {
    output.put_u16(range.start.row as u16);
    output.put_u16(range.end.row as u16);
    output.put_u16(range.start.column as u16);
    output.put_u16(range.end.column as u16);
}

/// Перечень областей вместе с их числом.
pub fn put_all(ranges: &[Range], output: &mut Vec<u8>) {
    output.put_u16(ranges.len() as u16);
    ranges.iter().for_each(|range| put(range, output));
}

/// Наименьшая область, в которой лежат все.
pub fn bounds(ranges: &[Range]) -> Range {
    let start = corner(ranges);
    let row = ranges.iter().map(|range| range.end.row).max();
    let column = ranges.iter().map(|range| range.end.column).max();
    Range::new(start, Cell::new(row.unwrap_or(0), column.unwrap_or(0)))
}

/// Ячейка, от которой отсчитаны ссылки правила.
pub fn corner(ranges: &[Range]) -> Cell {
    crate::read::origin(ranges)
}

/// Токены формулы правила. `None` — в правилах её не бывает: в ней другой
/// лист или постоянный массив.
pub fn formula(text: &str, kind: Kind, base: Cell, links: &mut Links) -> Option<Vec<u8>> {
    let text = text.trim_start_matches('=');
    let expr = parse(text, Language::English, RefStyle::A1, base).ok()?;
    let mut is_outside = false;
    expr.visit(&mut |node| {
        if let Expr::Reference(own) = node {
            is_outside |= own.sheets.is_some();
        }
    });
    if is_outside {
        return None;
    }
    let own = links.encode(text, kind, base)?;
    own.extra.is_empty().then_some(own.tokens)
}
