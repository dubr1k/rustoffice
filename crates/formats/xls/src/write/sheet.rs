//! Поток одного листа.

use ro_calc::Range;
use ro_codecs::bytes::Put;
use ro_ledger::Sheet;
use ro_odraw::Hyperlink;
use ro_sheets::LinkTarget;
use ro_xlsx::units;

use super::cells::{self, Cells};
use super::colors::precise;
use super::loss::Loss;
use super::prepare::{LAST_COLUMN, LAST_ROW, clip};
use super::stream::Stream;
use super::{Book, checks, draw, filter, looks, page, ranges, rules, start};
use crate::ids;

/// Больше объединений в одну запись не помещается.
const MAX_MERGED: usize = 1027;
/// Предел ссылок на листе.
const MAX_LINKS: usize = 65_530;
/// Вид объекта гиперссылки.
const LINK_CLASS: [u8; 16] = [
    0xD0, 0xC9, 0xEA, 0x79, 0xF9, 0xBA, 0xCE, 0x11, 0x8C, 0x82, 0x00, 0xAA, 0x00, 0x4B, 0xA9, 0x0B,
];

pub fn write(index: usize, sheet: &Sheet, book: &mut Book) -> Result<Stream, crate::XlsError> {
    let mut output = Stream::default();
    let extras = &sheet.extras;
    book.links.sheet = Some(index);
    start(0x10, &mut output);
    calculation(book.prepared.ledger.iteration, &mut output);
    let setup = &extras.print;
    output.word(ids::PRINT_HEADINGS, u16::from(setup.has_headings));
    output.word(ids::PRINT_GRID, u16::from(setup.has_grid));
    output.word(ids::GRID_SET, 1);
    outline(sheet, &mut output);
    let mut height = u16::from(sheet.default_height.is_some())
        .to_le_bytes()
        .to_vec();
    height.put_u16(sheet.default_height.map_or(300, cells::twips));
    output.put(ids::DEFAULT_HEIGHT, &height);
    // Итоги групп снизу и справа, знаки групп показаны.
    let fitted = u16::from(page::is_fitted(setup)) << 8;
    output.word(ids::WSBOOL, 0x04C1 | fitted);
    page::breaks(setup, &mut output);
    page::put(setup, &mut output);
    if let Some(own) = &extras.protection {
        crate::protection::sheet(own, &mut output)?;
    }
    super::scenarios::put(&extras.scenarios, &mut output)?;
    output.word(ids::DEFAULT_WIDTH, 8);
    let digit = book.prepared.ledger.digit();
    columns(sheet, digit, &mut output);
    if let Some(own) = &extras.filter {
        filter::put(own, &mut book.losses, &mut output);
    }
    Cells {
        looks: &book.prepared.ledger.looks,
        prepared: book.prepared,
        fonts: &mut book.fonts,
        strings: &mut book.strings,
        losses: &mut book.losses,
    }
    .put(index, sheet, &mut output);
    draw::write(index, sheet, book, &mut output);
    window(
        sheet,
        digit,
        index == book.prepared.ledger.active,
        &mut output,
    );
    merged(&sheet.merged, &mut output);
    let paints = (&mut book.links, &mut book.colors);
    rules::put(&extras.rules, paints, &mut book.losses, &mut output);
    links(sheet, book, &mut output);
    checks::put(
        &extras.validations,
        &mut book.links,
        &mut book.losses,
        &mut output,
    );
    if let Some(name) = &sheet.code_name {
        super::code_name(name, &mut output);
    }
    if let Some(tab) = sheet.tab {
        let mut data = looks::future(ids::SHEET_EXT);
        data.put_u32(0x28);
        let color = u32::from(book.colors.index(tab));
        data.put_u32(color);
        data.put_u32(color);
        precise(tab, &mut data);
        output.put(ids::SHEET_EXT, &data);
    }
    if let Some(own) = &extras.protection {
        crate::protection::rights(own, &mut output);
    }
    output.put(ids::EOF, &[]);
    book.links.sheet = None;
    Ok(output)
}

/// Пересчёт: сам, до ста повторов, перед сохранением.
fn calculation(iteration: Option<(u32, f64)>, output: &mut Stream) {
    let (count, delta) = iteration.unwrap_or((100, 0.001));
    output.word(ids::CALC_MODE, 1);
    output.word(ids::CALC_COUNT, count.clamp(1, 32_767) as u16);
    output.word(ids::REFERENCE_MODE, 1);
    output.word(ids::CALC_ITERATIONS, u16::from(iteration.is_some()));
    output.put(ids::CALC_DELTA, &delta.to_le_bytes());
    output.word(ids::CALC_ON_SAVE, 1);
}

/// Поля для знаков групп строк и столбцов.
fn outline(sheet: &Sheet, output: &mut Stream) {
    let rows = sheet.rows.values().map(|own| own.level.min(7)).max();
    let columns = sheet.columns.iter().map(|own| own.level.min(7)).max();
    let count = |level: Option<u8>| match level.unwrap_or(0) {
        0 => 0,
        level => u16::from(level) + 1,
    };
    let mut data = vec![0; 4];
    data.put_u16(count(rows));
    data.put_u16(count(columns));
    output.put(ids::GUTTERS, &data);
}

/// Ширина в долях обычного знака.
fn width(points: f64, digit: f64) -> u16 {
    let own = units::width_characters(points, digit) * 256.0;
    own.round().clamp(0.0, 65_280.0) as u16
}

fn columns(sheet: &Sheet, digit: f64, output: &mut Stream) {
    for own in &sheet.columns {
        let points = own.width.or(sheet.default_width);
        let mut data = Vec::new();
        data.put_u16(own.first as u16);
        data.put_u16(own.last as u16);
        data.put_u16(width(points.unwrap_or(48.0), digit));
        data.put_u16(looks::place(own.look));
        let flags = u16::from(own.is_hidden)
            | u16::from(own.width.is_some()) << 1
            | u16::from(own.level.min(7)) << 8
            | u16::from(own.is_collapsed) << 12;
        data.put_u16(flags);
        data.put_u16(0);
        output.put(ids::COLINFO, &data);
    }
}

/// Вид окна: сетка, направление, масштаб и закреплённая часть.
fn window(sheet: &Sheet, digit: f64, is_active: bool, output: &mut Stream) {
    let (rows, columns) = (sheet.frozen.row, sheet.frozen.column);
    let is_frozen = (rows > 0 || columns > 0) && rows < LAST_ROW && columns < LAST_COLUMN;
    let flags = 0xB4
        | u16::from(!sheet.hides_grid) << 1
        | u16::from(is_frozen) << 3
        | u16::from(sheet.is_from_right) << 6
        | u16::from(is_frozen) << 8
        | u16::from(is_active) << 9
        | u16::from(is_active) << 10;
    let mut data = Vec::new();
    for value in [flags, 0, 0, 0x40, 0, 0, 0, 0, 0] {
        data.put_u16(value);
    }
    output.put(ids::WINDOW2, &data);
    if let Some(zoom) = sheet.zoom {
        let mut data = Vec::new();
        data.put_u16(zoom.clamp(10, 400) as u16);
        data.put_u16(100);
        output.put(ids::ZOOM, &data);
    }
    // Части окна: снизу справа, сверху справа, снизу слева, сверху слева.
    let mut panes = vec![3_u8];
    if is_frozen {
        let mut data = Vec::new();
        for value in [columns, rows, rows, columns] {
            data.put_u16(value as u16);
        }
        let active = match (rows > 0, columns > 0) {
            (true, true) => 0,
            (false, true) => 1,
            _ => 2,
        };
        data.put(&[active, 0]);
        output.put(ids::PANE, &data);
        panes = match active {
            0 => vec![3, 1, 2, 0],
            other => vec![3, other],
        };
    }
    for pane in panes {
        let mut data = vec![pane];
        data.put(&[0; 6]);
        data.put_u16(1);
        data.put(&[0; 6]);
        output.put(ids::SELECTION, &data);
    }
    if let Some(points) = sheet.default_width {
        output.word(ids::STANDARD_WIDTH, width(points, digit));
    }
}

fn merged(own: &[Range], output: &mut Stream) {
    for part in own.chunks(MAX_MERGED) {
        let mut data = Vec::new();
        ranges::put_all(part, &mut data);
        output.put(ids::MERGED, &data);
    }
}

fn links(sheet: &Sheet, book: &mut Book, output: &mut Stream) {
    for own in sheet.extras.links.iter().take(MAX_LINKS) {
        let Some(range) = clip(own.range) else {
            book.losses.add(Loss::Clipped);
            continue;
        };
        let target = match &own.target {
            LinkTarget::Address(address) | LinkTarget::Foreign(address) => {
                let (address, place) = match address.split_once('#') {
                    Some((address, place)) => (address, Some(place.to_owned())),
                    None => (address.as_str(), None),
                };
                Hyperlink {
                    address: Some(address.to_owned()),
                    place,
                }
            }
            LinkTarget::Place(place) => Hyperlink {
                address: None,
                place: Some(place.clone()),
            },
        };
        let mut data = Vec::new();
        ranges::put(&range, &mut data);
        data.put(&LINK_CLASS);
        target.put(&mut data);
        output.put(ids::HYPERLINK, &data);
        if !own.tip.is_empty() {
            let mut data = ids::HYPERLINK_TIP.to_le_bytes().to_vec();
            ranges::put(&range, &mut data);
            data.put_utf16(&own.tip);
            data.put_u16(0);
            output.put(ids::HYPERLINK_TIP, &data);
        }
    }
}
