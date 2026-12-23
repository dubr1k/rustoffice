//! Печать: бумага, поля, колонтитулы, разрывы и служебные имена.

use std::collections::BTreeSet;

use ro_calc::{MAX_COLUMNS, MAX_ROWS};
use ro_codecs::bytes::Bytes;
use ro_sheets::{PrintScale, PrintSetup};

use super::globals::{Globals, Service};
use crate::record::Record;
use crate::{ids, text};

/// Последняя строка и столбец двоичной книги.
const LAST_ROW: u32 = 0xFFFF;
const LAST_COLUMN: u32 = 0xFF;

/// Возвращает `false`, если запись к печати не относится.
pub(super) fn record(record: &Record, setup: &mut PrintSetup) -> bool {
    let mut input = record.input();
    match record.id {
        ids::HEADER => setup.header = text::long(&mut input).unwrap_or_default(),
        ids::FOOTER => setup.footer = text::long(&mut input).unwrap_or_default(),
        ids::MARGIN_LEFT..=ids::MARGIN_BOTTOM => {
            margin(&mut input, usize::from(record.id - ids::MARGIN_LEFT), setup);
        }
        ids::PRINT_HEADINGS => setup.has_headings = input.u16() == Some(1),
        ids::PRINT_GRID => setup.has_grid = input.u16() == Some(1),
        ids::CENTER_ACROSS => setup.is_centered[0] = input.u16() == Some(1),
        ids::CENTER_DOWN => setup.is_centered[1] = input.u16() == Some(1),
        ids::ROW_BREAKS => setup.row_breaks = breaks(input, LAST_ROW),
        ids::COLUMN_BREAKS => setup.column_breaks = breaks(input, LAST_COLUMN),
        ids::WSBOOL => {
            if input.u16().is_some_and(|flags| flags & 0x100 != 0) {
                // Числа страниц стоят в следующей записи.
                setup.scale = PrintScale::Fit { wide: 1, tall: 1 };
            }
        }
        ids::SETUP => {
            paper(input, setup);
        }
        _ => return false,
    }
    true
}

fn margin(input: &mut Bytes, at: usize, setup: &mut PrintSetup) {
    if let Some(value) = input.f64().filter(|value| (0.0..=50.0).contains(value)) {
        setup.margins[at] = value;
    }
}

fn paper(mut input: Bytes, setup: &mut PrintSetup) -> Option<()> {
    let (code, scale) = (input.u16()?, input.u16()?);
    input.skip(2)?;
    let (wide, tall) = (input.u16()?, input.u16()?);
    let flags = input.u16()?;
    input.skip(4)?;
    setup.goes_across = flags & 1 != 0;
    // Без сведений о принтере бумага и масштаб в записи случайные.
    let is_known = flags & 4 == 0;
    if is_known {
        setup.paper = u32::from(code).max(1);
        if flags & 0x40 == 0 {
            setup.is_landscape = flags & 2 == 0;
        }
    }
    match &mut setup.scale {
        PrintScale::Fit {
            wide: across,
            tall: down,
        } => (*across, *down) = (u32::from(wide.min(32_767)), u32::from(tall.min(32_767))),
        // Нулевой масштаб пишут программы, которые его не задали.
        PrintScale::Percent(own) if is_known && scale > 0 => {
            *own = u32::from(scale).clamp(10, 400);
        }
        PrintScale::Percent(_) => {}
    }
    margin(&mut input, 4, setup);
    margin(&mut input, 5, setup);
    Some(())
}

fn breaks(mut input: Bytes, last: u32) -> BTreeSet<u32> {
    let count = input.u16().unwrap_or(0);
    let mut lines = BTreeSet::new();
    for _ in 0..count {
        let Some(line) = input.u16().map(u32::from) else {
            break;
        };
        input.skip(4);
        if (1..=last).contains(&line) && lines.len() < PrintSetup::MAX_BREAKS {
            lines.insert(line);
        }
    }
    lines
}

/// Область печати и повторяемые строки и столбцы.
pub(super) fn names(globals: &Globals, sheet: usize, setup: &mut PrintSetup) {
    setup.areas = globals.service(Service::PrintArea, sheet);
    for range in globals.service(Service::PrintTitles, sheet) {
        let (start, end) = (range.start, range.end);
        if end.column >= LAST_COLUMN && start.column == 0 {
            setup.title_rows = Some((start.row, end.row.min(MAX_ROWS - 1)));
        } else if end.row >= LAST_ROW && start.row == 0 {
            setup.title_columns = Some((start.column, end.column.min(MAX_COLUMNS - 1)));
        }
    }
}
