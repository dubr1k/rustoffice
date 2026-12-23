//! Ячейки: значения, формулы и оформление.

use std::collections::BTreeMap;

use ro_calc::{Cell, Formula, FormulaKind, Range, Value};
use ro_codecs::bytes::Bytes;
use ro_i18n::Language;
use ro_ledger::{Entry, Run};
use ro_ptg::error_of;

use super::globals::Globals;
use crate::lost::{Loss, Lost};
use crate::record::Record;
use crate::text::{self, Rich, Spread};
use crate::{XlsError, ids, links};

/// Предел ячеек книги.
const MAX_CELLS: usize = 5_000_000;

/// Общая формула области. Её ссылки отсчитаны от каждой ячейки.
struct Shared {
    range: Range,
    /// Ячейка, после которой записана формула.
    owner: Cell,
    tokens: Vec<u8>,
    extra: Vec<u8>,
}

pub(super) struct Cells<'a> {
    globals: &'a Globals,
    pub cells: BTreeMap<Cell, Entry>,
    shared: Vec<Shared>,
    arrays: Vec<Range>,
    /// Ячейки, которые пользуются чужой формулой.
    members: Vec<(Cell, Cell)>,
    last: Option<Cell>,
    /// Сколько ячеек уже есть в книге.
    count: usize,
}

/// Область с однобайтовыми столбцами.
fn narrow(input: &mut Bytes) -> Option<Range> {
    let (top, bottom) = (input.u16()?, input.u16()?);
    let [left, right] = input.array()?;
    Some(Range::new(
        Cell::new(u32::from(top), u32::from(left)),
        Cell::new(u32::from(bottom), u32::from(right)),
    ))
}

pub(super) fn cell(input: &mut Bytes) -> Option<Cell> {
    Some(Cell::new(u32::from(input.u16()?), u32::from(input.u16()?)))
}

/// Длина формулы, токены и дополнительные данные за ними.
fn formula<'a>(input: &mut Bytes<'a>) -> Option<(&'a [u8], &'a [u8])> {
    let size = usize::from(input.u16()?);
    Some((input.take(size)?, input.rest()))
}

fn parse(text: &str, kind: FormulaKind, cell: Cell) -> Option<Formula> {
    Formula::parse(text, Language::English, kind, cell).ok()
}

/// Число в четырёх байтах: целое или старшая часть дробного, иногда
/// увеличенное в сто раз.
pub(super) fn packed(raw: u32) -> f64 {
    let value = if raw & 2 != 0 {
        f64::from(raw as i32 >> 2)
    } else {
        f64::from_bits(u64::from(raw & !3) << 32)
    };
    if raw & 1 != 0 { value / 100.0 } else { value }
}

fn number(value: f64) -> Value {
    if value.is_finite() {
        Value::Number(value)
    } else {
        Value::Error(ro_calc::ErrorKind::Num)
    }
}

pub(super) fn logical(code: u8, is_error: bool) -> Value {
    if is_error {
        Value::Error(error_of(code).unwrap_or(ro_calc::ErrorKind::Value))
    } else {
        Value::Bool(code != 0)
    }
}

impl<'a> Cells<'a> {
    pub fn new(globals: &'a Globals, count: usize) -> Self {
        Self {
            globals,
            cells: BTreeMap::new(),
            shared: Vec::new(),
            arrays: Vec::new(),
            members: Vec::new(),
            last: None,
            count,
        }
    }

    /// Сколько ячеек в книге вместе с этим листом.
    pub fn count(&self) -> usize {
        self.count
    }

    /// Возвращает `false`, если запись к ячейкам не относится.
    pub fn record(&mut self, record: &Record, lost: &mut Lost) -> Result<bool, XlsError> {
        let known = match record.id {
            ids::BLANK | ids::NUMBER | ids::LABEL | ids::LABEL_SST | ids::BOOL_ERROR | ids::RK => {
                self.plain(record)
            }
            ids::MULTI_RK | ids::MULTI_BLANK => self.several(record),
            ids::FORMULA => self.formula(record, lost),
            ids::STRING => self.string(record),
            ids::SHARED_FORMULA => self.share(record.input()),
            ids::ARRAY => self.array(record.input(), lost),
            ids::TABLE => {
                lost.add(Loss::DataTable);
                Some(())
            }
            _ => return Ok(false),
        };
        if known.is_none() {
            lost.add(Loss::Damaged);
        }
        if self.count > MAX_CELLS {
            return Err(XlsError::TooLarge);
        }
        Ok(true)
    }

    fn put(&mut self, cell: Cell, entry: Entry) {
        self.count += 1;
        self.cells.insert(cell, entry);
    }

    fn plain(&mut self, record: &Record) -> Option<()> {
        let mut input = record.input();
        let place = cell(&mut input)?;
        let look = self.globals.look(input.u16()?);
        let mut entry = Entry {
            look,
            ..Entry::default()
        };
        match record.id {
            ids::NUMBER => entry.value = number(input.f64()?),
            ids::RK => entry.value = number(packed(input.u32()?)),
            ids::BOOL_ERROR => {
                let [code, is_error] = input.array()?;
                entry.value = logical(code, is_error != 0);
            }
            ids::LABEL => entry.value = Value::text(text::long(&mut input)?),
            ids::LABEL_SST => {
                let index = input.u32()? as usize;
                let rich = self.globals.strings.get(index)?;
                entry.value = Value::text(rich.text());
                entry.runs = self.runs(rich);
            }
            _ => {}
        }
        self.put(place, entry);
        Some(())
    }

    fn runs(&self, rich: &Rich) -> Vec<Run> {
        if rich.runs.is_empty() {
            return Vec::new();
        }
        let mut output = Vec::new();
        let mut push = |from: usize, to: usize, font: Option<u16>| {
            let from = from.min(rich.units.len());
            let part = &rich.units[from..to.clamp(from, rich.units.len())];
            if !part.is_empty() {
                output.push(Run {
                    text: String::from_utf16_lossy(part),
                    font: font.and_then(|index| self.globals.font(index)).cloned(),
                });
            }
        };
        push(0, rich.runs[0].0, None);
        for (index, (from, font)) in rich.runs.iter().enumerate() {
            let to = rich.runs.get(index + 1).map_or(usize::MAX, |next| next.0);
            push(*from, to, Some(*font));
        }
        output
    }

    fn several(&mut self, record: &Record) -> Option<()> {
        let mut input = record.input();
        let place = cell(&mut input)?;
        let is_blank = record.id == ids::MULTI_BLANK;
        let size = if is_blank { 2 } else { 6 };
        let mut column = place.column;
        // В конце записи стоит номер последнего столбца.
        while input.len() >= size + 2 {
            let look = self.globals.look(input.u16()?);
            let value = if is_blank {
                Value::Blank
            } else {
                number(packed(input.u32()?))
            };
            let entry = Entry {
                value,
                look,
                ..Entry::default()
            };
            self.put(Cell::new(place.row, column), entry);
            column += 1;
        }
        Some(())
    }

    fn formula(&mut self, record: &Record, lost: &mut Lost) -> Option<()> {
        let mut input = record.input();
        let place = cell(&mut input)?;
        let look = self.globals.look(input.u16()?);
        let result = input.array::<8>()?;
        let value = match result {
            [kind, _, code, _, _, _, 0xFF, 0xFF] => match kind {
                1 | 2 => logical(code, kind == 2),
                // Сама строка лежит в следующей записи.
                _ => Value::text(""),
            },
            _ => number(f64::from_le_bytes(result)),
        };
        input.skip(6)?;
        let (tokens, extra) = formula(&mut input)?;
        let mut entry = Entry {
            value,
            look,
            ..Entry::default()
        };
        match self.globals.links.tokens(tokens, extra, place, false) {
            links::Formula::Text(text) => {
                entry.formula = parse(&text, FormulaKind::Legacy, place).map(Into::into);
                if entry.formula.is_none() {
                    self.globals.links.lose(lost);
                }
            }
            links::Formula::Member(owner) => self.members.push((place, owner)),
            links::Formula::DataTable => lost.add(Loss::DataTable),
            links::Formula::Unknown => self.globals.links.lose(lost),
        }
        self.last = Some(place);
        self.put(place, entry);
        Some(())
    }

    /// Строка, которую вернула последняя формула.
    fn string(&mut self, record: &Record) -> Option<()> {
        let mut input = record.input();
        let count = usize::from(input.u16()?);
        let is_wide = input.u8()? & 1 != 0;
        let units = Spread::new(record, 3).units(count, is_wide)?;
        let entry = self.cells.get_mut(&self.last?)?;
        entry.value = Value::text(String::from_utf16_lossy(&units));
        Some(())
    }

    fn share(&mut self, mut input: Bytes) -> Option<()> {
        let range = narrow(&mut input)?;
        input.skip(2)?;
        let (tokens, extra) = formula(&mut input)?;
        self.shared.push(Shared {
            range,
            owner: self.last?,
            tokens: tokens.to_vec(),
            extra: extra.to_vec(),
        });
        Some(())
    }

    fn array(&mut self, mut input: Bytes, lost: &mut Lost) -> Option<()> {
        let range = narrow(&mut input)?;
        input.skip(6)?;
        let (tokens, extra) = formula(&mut input)?;
        let place = range.start;
        self.arrays.push(range);
        let text = self
            .globals
            .links
            .tokens(tokens, extra, place, false)
            .text();
        let kind = FormulaKind::Array {
            rows: range.end.row - range.start.row + 1,
            columns: range.end.column - range.start.column + 1,
        };
        let formula = text.and_then(|text| parse(&text, kind, place));
        if formula.is_none() {
            self.globals.links.lose(lost);
        }
        self.cells.get_mut(&place)?.formula = formula.map(Into::into);
        Some(())
    }

    /// Подставляет общие формулы: они записаны после первой своей ячейки.
    pub fn finish(mut self, lost: &mut Lost) -> BTreeMap<Cell, Entry> {
        for (place, owner) in std::mem::take(&mut self.members) {
            if self.arrays.iter().any(|range| range.contains(place)) {
                continue;
            }
            let shared = self.shared.iter();
            let known = shared
                .clone()
                .find(|own| own.owner == owner || own.range.start == owner)
                .or_else(|| shared.rev().find(|own| own.range.contains(place)));
            let formula = known.and_then(|own| {
                let links = &self.globals.links;
                let text = links.tokens(&own.tokens, &own.extra, place, false).text()?;
                parse(&text, FormulaKind::Legacy, place)
            });
            match self.cells.get_mut(&place) {
                Some(entry) if formula.is_some() => entry.formula = formula.map(Into::into),
                _ => self.globals.links.lose(lost),
            }
        }
        self.cells
    }
}
