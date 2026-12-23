//! Строки и ячейки листа.

use std::collections::BTreeSet;

use ro_calc::{Cell, Value};
use ro_codecs::bytes::Put;
use ro_ledger::{Entry, Look, Row, Sheet};
use ro_ptg::error_code;

use super::fonts::Fonts;
use super::loss::{Loss, Losses};
use super::prepare::{LAST_COLUMN, Prepared};
use super::stream::Stream;
use super::strings::Strings;
use super::{looks, text};
use crate::ids;

/// Строк в одном блоке: сначала идут их описания, затем ячейки.
const BLOCK: usize = 32;
/// Обычная высота строки в двадцатых долях пункта.
const HEIGHT: u16 = 300;
/// Поля ячейки по ширине в пунктах.
const PADDING: f64 = 4.0;
/// Средняя ширина буквы и высота строки текста в долях кегля.
const LETTER: f64 = 0.55;
const LINE: f64 = 1.3;
/// Целые числа, которые помещаются в короткую запись.
const SMALL: f64 = 536_870_911.0;

pub struct Cells<'a> {
    pub looks: &'a [Look],
    pub prepared: &'a Prepared,
    pub fonts: &'a mut Fonts,
    pub strings: &'a mut Strings,
    pub losses: &'a mut Losses,
}

impl Cells<'_> {
    pub fn put(&mut self, index: usize, sheet: &Sheet, output: &mut Stream) {
        let rows = sheet.cells.keys().map(|cell| cell.row);
        let rows: BTreeSet<u32> = rows.chain(sheet.rows.keys().copied()).collect();
        let rows: Vec<u32> = rows.into_iter().collect();
        dimensions(sheet, &rows, output);
        for block in rows.chunks(BLOCK) {
            for row in block {
                put_row(sheet, *row, self.fitted(sheet, *row), output);
            }
            for row in block {
                let line = Cell::new(*row, 0)..=Cell::new(*row, LAST_COLUMN);
                for (cell, entry) in sheet.cells.range(line) {
                    self.cell((index, *cell), entry, output);
                }
            }
        }
    }

    /// Высота строки с переносом текста, если её никто не задал. Шрифтов здесь
    /// нет, поэтому ширина букв берётся средней.
    fn fitted(&self, sheet: &Sheet, row: u32) -> Option<f64> {
        if sheet.rows.get(&row).is_some_and(|own| own.height.is_some()) {
            return None;
        }
        let line = Cell::new(row, 0)..=Cell::new(row, LAST_COLUMN);
        let tall = sheet.cells.range(line).filter_map(|(cell, entry)| {
            let look = self.looks.get(entry.look)?;
            let Value::Text(text) = &entry.value else {
                return None;
            };
            // Объединённые ячейки Excel при подборе тоже не смотрит.
            let is_plain = look.wrap && look.rotation == 0;
            if !is_plain || sheet.merged.iter().any(|own| own.contains(*cell)) {
                return None;
            }
            let room = (sheet.width(cell.column) - PADDING) / (look.font.size * LETTER);
            let count = lines(text, room.max(1.0) as usize);
            (count > 1).then(|| (count as f64 * look.font.size * LINE).ceil())
        });
        let usual = sheet.default_height.unwrap_or(f64::from(HEIGHT) / 20.0);
        tall.max_by(f64::total_cmp).filter(|own| *own > usual)
    }

    fn cell(&mut self, place: (usize, Cell), entry: &Entry, output: &mut Stream) {
        let cell = place.1;
        let mut data = Vec::new();
        data.put_u16(cell.row as u16);
        data.put_u16(cell.column as u16);
        data.put_u16(looks::place(entry.look));
        if let Some(formula) = self.prepared.formulas.get(&place) {
            let owner = self.prepared.members.get(&place);
            if owner.is_some() {
                return self.member(&mut data, cell, entry, Some(place), output);
            }
            put_result(&entry.value, &mut data);
            data.put_u16(formula.tokens.len() as u16);
            data.put(&formula.tokens);
            data.put(&formula.extra);
            output.put(ids::FORMULA, &data);
            return put_text(&entry.value, output);
        }
        if let Some(owner) = self.prepared.members.get(&place) {
            return self.member(&mut data, *owner, entry, None, output);
        }
        match &entry.value {
            Value::Number(number) => {
                let is_small = number.fract() == 0.0
                    && number.abs() <= SMALL
                    && !(*number == 0.0 && number.is_sign_negative());
                if is_small {
                    data.put_i32((*number as i32) << 2 | 2);
                    output.put(ids::RK, &data);
                } else {
                    data.put_f64(*number);
                    output.put(ids::NUMBER, &data);
                }
            }
            Value::Text(text) => {
                let runs = self.runs(entry);
                data.put_u32(self.strings.index(text, runs));
                output.put(ids::LABEL_SST, &data);
            }
            Value::Bool(value) => {
                data.put(&[u8::from(*value), 0]);
                output.put(ids::BOOL_ERROR, &data);
            }
            Value::Error(kind) => {
                data.put(&[error_code(*kind), 1]);
                output.put(ids::BOOL_ERROR, &data);
            }
            _ => output.put(ids::BLANK, &data),
        }
    }

    /// Ячейка формулы массива. Сама формула идёт за первой из них.
    fn member(
        &self,
        data: &mut Vec<u8>,
        owner: Cell,
        entry: &Entry,
        first: Option<(usize, Cell)>,
        output: &mut Stream,
    ) {
        put_result(&entry.value, data);
        data.put_u16(5);
        data.put_u8(0x01);
        data.put_u16(owner.row as u16);
        data.put_u16(owner.column as u16);
        output.put(ids::FORMULA, data);
        if let Some(place) = first
            && let Some(formula) = self.prepared.formulas.get(&place)
            && let Some(ro_calc::FormulaKind::Array { rows, columns }) =
                entry.formula.as_ref().map(|own| own.kind)
        {
            let mut data = Vec::new();
            data.put_u16(owner.row as u16);
            data.put_u16((owner.row + rows.max(1) - 1) as u16);
            data.put_u8(owner.column as u8);
            data.put_u8((owner.column + columns.max(1) - 1) as u8);
            data.put(&[0; 6]);
            data.put_u16(formula.tokens.len() as u16);
            data.put(&formula.tokens);
            data.put(&formula.extra);
            output.put(ids::ARRAY, &data);
        }
        put_text(&entry.value, output);
    }

    /// Места смены шрифта. Первый кусок без своего шрифта их не требует.
    fn runs(&mut self, entry: &Entry) -> Vec<(u16, u16)> {
        let mut output = Vec::new();
        if entry.runs.iter().all(|run| run.font.is_none()) {
            return output;
        }
        let looks = &self.prepared.ledger.looks;
        let usual = looks.get(entry.look).map(|look| &look.font);
        let mut at = 0;
        for run in &entry.runs {
            let font = run.font.as_ref().or(usual);
            let index = font.and_then(|font| self.fonts.index(font));
            if font.is_some() && index.is_none() {
                self.losses.add(Loss::Look);
            }
            if at > 0 || run.font.is_some() {
                output.push((at as u16, index.unwrap_or(0)));
            }
            at += run.text.encode_utf16().count();
        }
        output
    }
}

/// Итог формулы и признаки пересчёта за ним.
fn put_result(value: &Value, output: &mut Vec<u8>) {
    let special = |kind: u8, code: u8| [kind, 0, code, 0, 0, 0, 0xFF, 0xFF];
    let result = match value {
        Value::Number(number) => number.to_le_bytes(),
        Value::Bool(value) => special(1, u8::from(*value)),
        Value::Error(kind) => special(2, error_code(*kind)),
        Value::Text(text) if !text.is_empty() => special(0, 0),
        Value::Text(_) => special(3, 0),
        _ => 0.0_f64.to_le_bytes(),
    };
    output.put(&result);
    output.put(&[0; 6]);
}

/// Строка, которую вернула формула.
fn put_text(value: &Value, output: &mut Stream) {
    if let Value::Text(own) = value
        && !own.is_empty()
    {
        let units = text::units(own, 32_767);
        let is_wide = text::is_wide(&units);
        let mut head = Vec::new();
        head.put_u16(units.len() as u16);
        head.put_u8(u8::from(is_wide));
        let mut spread = super::stream::Spread::new(head);
        spread.units(&units, is_wide);
        output.parts(ids::STRING, &spread.parts);
    }
}

/// Занятая часть листа.
fn dimensions(sheet: &Sheet, rows: &[u32], output: &mut Stream) {
    let columns = sheet.cells.keys().map(|cell| cell.column);
    let left = columns.clone().min().unwrap_or(0);
    let right = columns.max().map_or(0, |column| column + 1);
    let mut data = Vec::new();
    data.put_u32(rows.first().copied().unwrap_or(0));
    data.put_u32(rows.last().map_or(0, |row| row + 1));
    data.put_u16(left as u16);
    data.put_u16(right as u16);
    data.put_u16(0);
    output.put(ids::DIMENSIONS, &data);
}

/// `fitted` — высота по содержимому: Excel берёт её из файла и сам старую
/// книгу не пересчитывает.
fn put_row(sheet: &Sheet, index: u32, fitted: Option<f64>, output: &mut Stream) {
    let own = sheet.rows.get(&index).copied().unwrap_or(Row::default());
    let line = Cell::new(index, 0)..=Cell::new(index, LAST_COLUMN);
    let mut columns = sheet.cells.range(line).map(|(cell, _)| cell.column);
    let first = columns.next().unwrap_or(0);
    let last = columns.next_back().unwrap_or(first);
    let has_cells = sheet.cells.contains_key(&Cell::new(index, first));
    let mut data = Vec::new();
    data.put_u16(index as u16);
    data.put_u16(first as u16);
    data.put_u16(if has_cells {
        last as u16 + 1
    } else {
        first as u16
    });
    let height = own.height.or(fitted).or(sheet.default_height);
    data.put_u16(height.map_or(HEIGHT, twips));
    data.put_u32(0);
    let flags = own.level.min(7)
        | u8::from(own.is_collapsed) << 4
        | u8::from(own.is_hidden) << 5
        | u8::from(own.height.is_some()) << 6
        | u8::from(own.look.is_some()) << 7;
    data.put(&[flags, 1]);
    data.put_u16(own.look.map_or(looks::place(0), looks::place));
    output.put(ids::ROW, &data);
}

/// Сколько строк займёт текст с переносом по словам.
fn lines(text: &str, room: usize) -> usize {
    let of_line = |line: &str| {
        let (mut count, mut used) = (1, 0);
        for word in line.split(' ') {
            let size = word.chars().count();
            if used > 0 && used + 1 + size > room {
                count += 1;
                used = 0;
            }
            // Слово шире столбца делится на части.
            let whole = used + usize::from(used > 0) + size;
            count += whole.saturating_sub(1) / room;
            used = match whole > room {
                true => (whole - 1) % room + 1,
                false => whole,
            };
        }
        count
    };
    text.split('\n').map(of_line).sum()
}

/// Высота строки в двадцатых долях пункта.
pub fn twips(points: f64) -> u16 {
    (points * 20.0).round().clamp(2.0, 8179.0) as u16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_text_takes_several_lines() {
        assert_eq!(lines("", 10), 1);
        assert_eq!(lines("одна строка", 11), 1);
        assert_eq!(lines("одна строка", 10), 2);
        assert_eq!(lines("одна\nещё", 10), 2);
        assert_eq!(lines("непереносимое", 5), 3);
        assert_eq!(lines("а непереносимое", 5), 4);
    }
}
