//! Лист: строки, столбцы, вид окна и всё, что лежит поверх ячеек.

use ro_calc::{Cell, Range};
use ro_codecs::bytes::Bytes;
use ro_ledger::{Columns, Row, Sheet};
use ro_sheets::{Hyperlink, LinkTarget};
use ro_xlsx::units;

use super::cells::Cells;
use super::draw::Objects;
use super::filter::Filters;
use super::globals::{Bound, Globals, SheetKind};
use super::rules::Rules;
use super::{checks, page};
use crate::lost::{Loss, Lost};
use crate::record::{Record, Records};
use crate::{XlsError, ids, text};

const MAX_COLUMN: u32 = 255;

/// Лист из потока. `index` — его номер в общей модели.
pub(super) fn read(
    stream: &[u8],
    bound: &Bound,
    index: usize,
    globals: &Globals,
    count: &mut usize,
    lost: &mut Lost,
) -> Result<Sheet, XlsError> {
    let mut sheet = Globals::sheet(bound);
    let mut cells = Cells::new(globals, *count);
    let mut rules = Rules::new(globals);
    let mut filters = Filters::default();
    let mut scenarios = super::scenarios::Scenarios::default();
    let mut protection = crate::protection::Reader::default();
    let mut objects = Objects::new(globals, index);
    let mut is_frozen = false;
    let mut depth = 0_u32;
    let mut is_view = false;
    if bound.kind == SheetKind::Chart {
        lost.add(Loss::ChartSheet);
        objects.whole_chart();
    }
    for record in Records::new(stream, bound.place) {
        // Внутри листа лежат вложенные потоки диаграмм.
        match record.id {
            ids::BOF => depth += 1,
            ids::EOF => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    break;
                }
            }
            _ => {}
        }
        // Личное представление повторяет печать, отбор и закрепление по-своему.
        if depth <= 1 && matches!(record.id, ids::VIEW_START | ids::VIEW_END) {
            is_view = record.id == ids::VIEW_START;
            continue;
        }
        if is_view || objects.record(&record, depth, lost) || depth > 1 {
            continue;
        }
        if protection.record(&record)?
            || scenarios.record(&record, globals.country, lost)
            || cells.record(&record, lost)?
            || rules.record(&record, lost)
        {
            continue;
        }
        if filters.record(&record) || page::record(&record, &mut sheet.extras.print) {
            continue;
        }
        if common(&record, globals, &mut sheet, &mut is_frozen, lost).is_none() {
            lost.add(Loss::Damaged);
        }
    }
    *count = cells.count();
    sheet.cells = cells.finish(lost);
    sheet.extras.scenarios = scenarios.finish(lost);
    sheet.extras.protection = protection.sheet();
    sheet.extras.rules = rules.finish();
    sheet.extras.filter = filters.finish(globals, index);
    page::names(globals, index, &mut sheet.extras.print);
    // Место рисунка считается по размерам строк, поэтому они уже готовы.
    objects.finish(&mut sheet, lost);
    Ok(sheet)
}

/// Повторный счёт записан в начале каждого листа, хотя действует на книгу.
pub fn iteration(stream: &[u8], bound: &Bound) -> Option<(u32, f64)> {
    let (mut is_on, mut count, mut delta) = (false, 100, 0.001);
    let records = Records::new(stream, bound.place);
    for record in records.take_while(|own| !matches!(own.id, ids::DIMENSIONS | ids::EOF)) {
        let mut input = record.input();
        match record.id {
            ids::CALC_ITERATIONS => is_on = input.u16()? == 1,
            ids::CALC_COUNT => count = u32::from(input.u16()?),
            ids::CALC_DELTA => delta = input.f64()?,
            _ => {}
        }
    }
    is_on.then_some((count, delta))
}

fn common(
    record: &Record,
    globals: &Globals,
    sheet: &mut Sheet,
    is_frozen: &mut bool,
    lost: &mut Lost,
) -> Option<()> {
    let mut input = record.input();
    match record.id {
        ids::ROW => row(input, globals, sheet)?,
        ids::COLINFO => columns(input, globals, sheet)?,
        ids::DEFAULT_WIDTH if sheet.default_width.is_none() => {
            // Ширина в знаках без полей, которые Excel округляет до восьми
            // точек.
            let width = f64::from(input.u16()?);
            sheet.default_width = Some(units::width_base(width, globals.digit));
        }
        ids::STANDARD_WIDTH => {
            let width = f64::from(input.u16()?) / 256.0;
            sheet.default_width = Some(units::width_points(width, globals.digit));
        }
        ids::DEFAULT_HEIGHT => {
            input.skip(2)?;
            sheet.default_height = Some(f64::from(input.i16()?.max(0)) / 20.0);
        }
        ids::MERGED => {
            for _ in 0..input.u16()? {
                let range = wide(&mut input)?;
                let mut known = sheet.merged.iter();
                if !range.is_single() && known.all(|own| own.intersection(&range).is_none()) {
                    sheet.merged.push(range);
                }
            }
        }
        ids::WINDOW2 => {
            let flags = input.u16()?;
            sheet.hides_grid = flags & 2 == 0;
            sheet.is_from_right = flags & 0x40 != 0;
            *is_frozen = flags & 8 != 0;
        }
        ids::PANE if *is_frozen => {
            let (columns, rows) = (input.u16()?, input.u16()?);
            sheet.frozen = Cell::new(u32::from(rows), u32::from(columns));
        }
        ids::CODE_NAME => {
            let name = text::long(&mut input)?;
            sheet.code_name = (!name.is_empty()).then_some(name);
        }
        ids::ZOOM => {
            let (up, down) = (f64::from(input.i16()?), f64::from(input.i16()?));
            if down > 0.0 {
                sheet.zoom = Some((up / down * 100.0).round().clamp(10.0, 400.0) as u32);
            }
        }
        ids::SHEET_EXT => {
            input.skip(12)?;
            let size = input.u32()?;
            sheet.tab = globals.palette.color((input.u32()? & 0x7F) as u16);
            if size == 0x28 {
                input.skip(4)?;
                sheet.tab = globals.palette.precise(&mut input).or(sheet.tab);
            }
        }
        ids::HYPERLINK => {
            let range = wide(&mut input)?;
            input.skip(16)?;
            let link = ro_odraw::Hyperlink::read(&mut input)?;
            let target = match (link.address, link.place) {
                (Some(address), None) => LinkTarget::external(address),
                (Some(address), Some(place)) => LinkTarget::external(format!("{address}#{place}")),
                (None, Some(place)) => LinkTarget::Place(place),
                (None, None) => return Some(()),
            };
            sheet.extras.links.push(Hyperlink {
                range,
                target,
                tip: String::new(),
            });
        }
        ids::HYPERLINK_TIP => {
            input.skip(2)?;
            let range = wide(&mut input)?;
            let text = input.utf16(input.len() / 2)?;
            let mut links = sheet.extras.links.iter_mut().rev();
            if let Some(link) = links.find(|link| link.range == range) {
                text.trim_end_matches('\0').clone_into(&mut link.tip);
            }
        }
        ids::VALIDATION => match checks::read(input, globals) {
            Some(rule) => sheet.extras.validations.push(rule),
            None => lost.add(Loss::Validation),
        },
        ids::PIVOT_VIEW => lost.add(Loss::Pivot),
        ids::FEATURE => {
            input.skip(12)?;
            if input.u16()? == crate::protection::PROTECTION {
                lost.add(Loss::Protection);
            }
        }
        ids::QUERY => lost.add(Loss::Query),
        _ => {}
    }
    Some(())
}

/// Область с двухбайтовыми столбцами.
pub(super) fn wide(input: &mut Bytes) -> Option<Range> {
    let (top, bottom) = (input.u16()?, input.u16()?);
    let (left, right) = (input.u16()?, input.u16()?);
    let column = |value: u16| u32::from(value).min(MAX_COLUMN);
    Some(Range::new(
        Cell::new(u32::from(top), column(left)),
        Cell::new(u32::from(bottom), column(right)),
    ))
}

/// Перечень областей.
pub(super) fn areas(input: &mut Bytes) -> Option<Vec<Range>> {
    (0..input.u16()?).map(|_| wide(input)).collect()
}

fn row(mut input: Bytes, globals: &Globals, sheet: &mut Sheet) -> Option<()> {
    let index = u32::from(input.u16()?);
    input.skip(4)?;
    let height = input.u16()?;
    input.skip(4)?;
    let [flags, _] = input.array()?;
    let look = input.u16()? & 0x0FFF;
    let row = Row {
        height: (flags & 0x40 != 0).then(|| f64::from(height & 0x7FFF) / 20.0),
        look: (flags & 0x80 != 0).then(|| globals.look(look)),
        is_hidden: flags & 0x20 != 0,
        level: flags & 7,
        is_collapsed: flags & 0x10 != 0,
    };
    if row != Row::default() {
        sheet.rows.insert(index, row);
    }
    Some(())
}

fn columns(mut input: Bytes, globals: &Globals, sheet: &mut Sheet) -> Option<()> {
    let (first, last) = (u32::from(input.u16()?), u32::from(input.u16()?));
    let width = f64::from(input.u16()?) / 256.0;
    let look = globals.look(input.u16()?);
    let flags = input.u16()?;
    let last = last.min(MAX_COLUMN);
    if first > last {
        return None;
    }
    sheet.columns.push(Columns {
        first,
        last,
        width: Some(units::width_points(width, globals.digit)),
        look,
        is_hidden: flags & 1 != 0,
        level: (flags >> 8 & 7) as u8,
        is_collapsed: flags & 0x1000 != 0,
    });
    Some(())
}
