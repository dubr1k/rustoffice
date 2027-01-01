//! Именованные наборы входных значений для расчёта «что если».

use ro_codecs::bytes::Put;
use ro_sheets::Scenario;

use super::prepare::{LAST_COLUMN, LAST_ROW};
use super::stream::{LIMIT, Stream};
use super::text;
use crate::{XlsError, ids};

pub(super) fn put(items: &[Scenario], output: &mut Stream) -> Result<(), XlsError> {
    if items.is_empty() {
        return Ok(());
    }
    if items.len() > 250 {
        return Err(XlsError::Scenario);
    }
    let mut list = Vec::new();
    list.put_u16(items.len() as u16);
    // Выбор в диалоге и диапазон для отчёта после изменения листа устарели.
    list.put(&[0; 6]);
    output.put(ids::SCENARIO_LIST, &list);
    for item in items {
        output.put(ids::SCENARIO, &encode(item).ok_or(XlsError::Scenario)?);
    }
    Ok(())
}

fn encode(item: &Scenario) -> Option<Vec<u8>> {
    let count = item.cells.len();
    if !(1..=32).contains(&count) || item.name.trim().is_empty() {
        return None;
    }
    let mut data = Vec::new();
    data.put_u16(count as u16);
    data.put_u8(u8::from(item.is_locked));
    data.put_u8(u8::from(item.is_hidden));
    for field in [&item.name, &item.comment, &item.user] {
        data.put_u8(u8::try_from(field.encode_utf16().count()).ok()?);
    }
    text::plain(&text::units(&item.name, 255), &mut data);
    for field in [&item.user, &item.comment] {
        if !field.is_empty() {
            text::long(field, 255, &mut data);
        }
    }
    for (cell, _) in &item.cells {
        if cell.row > LAST_ROW || cell.column > LAST_COLUMN {
            return None;
        }
        data.put_u16(cell.row as u16);
        data.put_u16(cell.column as u16);
    }
    for (_, value) in &item.cells {
        let own = ro_xlsx::scenario_text(value);
        if own.encode_utf16().count() > 255 || ro_xlsx::scenario_value(&own) != *value {
            return None;
        }
        text::long(&own, 255, &mut data);
    }
    // У сценариев нет отдельных числовых форматов в модели редактора.
    for _ in 0..count {
        data.put_u16(0);
    }
    (data.len() <= LIMIT).then_some(data)
}
