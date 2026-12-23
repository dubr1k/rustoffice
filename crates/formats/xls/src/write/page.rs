//! Печать: бумага, поля, колонтитулы и разрывы.

use std::collections::BTreeSet;

use ro_calc::{Cell, Range};
use ro_codecs::bytes::Put;
use ro_sheets::{PrintScale, PrintSetup};

use super::names::{Links, PRINT_AREA, PRINT_TITLES};
use super::prepare::{LAST_COLUMN, LAST_ROW, clipped};
use super::stream::Stream;
use super::text;
use crate::ids;

const MAX_BREAKS: usize = 1026;

/// Подгонка под число страниц отмечена у листа, а не у страницы.
pub fn is_fitted(setup: &PrintSetup) -> bool {
    matches!(setup.scale, PrintScale::Fit { .. })
}

/// Разрывы страниц: стоят раньше остальных сведений о печати.
pub fn breaks(setup: &PrintSetup, output: &mut Stream) {
    lines(
        ids::ROW_BREAKS,
        &setup.row_breaks,
        (LAST_ROW, LAST_COLUMN),
        output,
    );
    lines(
        ids::COLUMN_BREAKS,
        &setup.column_breaks,
        (LAST_COLUMN, LAST_ROW),
        output,
    );
}

fn lines(id: u16, own: &BTreeSet<u32>, (last, across): (u32, u32), output: &mut Stream) {
    let own = own.iter().filter(|line| (1..=last).contains(*line));
    let own: Vec<u32> = own.copied().take(MAX_BREAKS).collect();
    if own.is_empty() {
        return;
    }
    let mut data = Vec::new();
    data.put_u16(own.len() as u16);
    for line in own {
        data.put_u16(line as u16);
        data.put_u16(0);
        data.put_u16(across as u16);
    }
    output.put(id, &data);
}

pub fn put(setup: &PrintSetup, output: &mut Stream) {
    for (id, own) in [(ids::HEADER, &setup.header), (ids::FOOTER, &setup.footer)] {
        let mut data = Vec::new();
        if !own.is_empty() {
            text::long(own, 255, &mut data);
        }
        output.put(id, &data);
    }
    output.word(ids::CENTER_ACROSS, u16::from(setup.is_centered[0]));
    output.word(ids::CENTER_DOWN, u16::from(setup.is_centered[1]));
    for (id, margin) in (ids::MARGIN_LEFT..=ids::MARGIN_BOTTOM).zip(setup.margins) {
        output.put(id, &margin.to_le_bytes());
    }
    let (percent, wide, tall) = match setup.scale {
        PrintScale::Percent(percent) => (percent.clamp(10, 400), 1, 1),
        PrintScale::Fit { wide, tall } => (100, wide.min(32_767), tall.min(32_767)),
    };
    let mut data = Vec::new();
    data.put_u16(setup.paper.min(0xFFFF) as u16);
    data.put_u16(percent as u16);
    data.put_u16(1);
    data.put_u16(wide as u16);
    data.put_u16(tall as u16);
    data.put_u16(u16::from(setup.goes_across) | u16::from(!setup.is_landscape) << 1);
    // Точек на дюйм по обеим сторонам.
    data.put_u16(600);
    data.put_u16(600);
    data.put_f64(setup.margins[4]);
    data.put_f64(setup.margins[5]);
    data.put_u16(1);
    output.put(ids::SETUP, &data);
}

/// Область печати и повторяемые строки и столбцы — служебные имена листа.
pub fn names(setup: &PrintSetup, sheet: usize, links: &mut Links) {
    let areas = clipped(&setup.areas);
    if !areas.is_empty() {
        links.service(PRINT_AREA, sheet, &areas);
    }
    let columns = setup
        .title_columns
        .map(|(first, last)| Range::new(Cell::new(0, first), Cell::new(LAST_ROW, last)));
    let rows = setup
        .title_rows
        .map(|(first, last)| Range::new(Cell::new(first, 0), Cell::new(last, LAST_COLUMN)));
    let titles: Vec<Range> = columns.into_iter().chain(rows).collect();
    let titles = clipped(&titles);
    if !titles.is_empty() {
        links.service(PRINT_TITLES, sheet, &titles);
    }
}
