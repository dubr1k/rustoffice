//! Ячейки листа в разметку `sheetData`.

use std::collections::HashMap;
use std::fmt::Write;

use ro_calc::{Cell, Range};
use ro_codecs::bytes::Bytes;
use ro_codecs::xml::escape_text;
use ro_ptg::error_of;
use ro_xlsx::text::encode;

use crate::context::{Context, Formula};
use crate::font::Font;
use crate::ids;
use crate::lost::Lost;
use crate::record::{Fields, Record};
use crate::rich;
use crate::xml::{Tag, close, number};

/// Ячейка, для которой ещё может прийти запись общей формулы или массива.
struct Pending {
    cell: Cell,
    tag: Tag,
    formula: Formula,
    /// Готовый тег `f`, когда формула записана отдельно.
    ready: Option<String>,
    always: bool,
    /// Тег со значением.
    value: String,
}

pub struct Cells<'a> {
    context: &'a Context,
    fonts: &'a [Font],
    /// Какие номера метаданных отмечают динамический массив.
    dynamic: &'a [bool],
    sheet: usize,
    output: String,
    row: Option<u32>,
    metadata: Option<u32>,
    pending: Option<Pending>,
    /// Номер общей формулы по её первой ячейке.
    shared: HashMap<Cell, u32>,
    arrays: Vec<Range>,
}

impl<'a> Cells<'a> {
    pub fn new(context: &'a Context, fonts: &'a [Font], dynamic: &'a [bool], sheet: usize) -> Self {
        Self {
            context,
            fonts,
            dynamic,
            sheet,
            output: "<sheetData>".to_owned(),
            row: None,
            metadata: None,
            pending: None,
            shared: HashMap::new(),
            arrays: Vec::new(),
        }
    }

    /// Возвращает `false`, если запись к ячейкам не относится.
    pub fn record(&mut self, record: Record, lost: &mut Lost) -> bool {
        match record.id {
            ids::ROW => {
                self.flush(lost);
                self.start_row(record.data);
            }
            ids::CELL_META => {
                self.flush(lost);
                let mut input = record.data;
                self.metadata = input.u32();
            }
            ids::CELL_BLANK..=ids::CELL_SHARED | ids::CELL_RICH => {
                self.flush(lost);
                self.plain(record);
            }
            ids::FORMULA_STRING..=ids::FORMULA_ERROR => {
                self.flush(lost);
                self.formula(record);
            }
            ids::ARRAY_FORMULA | ids::SHARED_FORMULA | ids::DATA_TABLE => {
                self.owner(record);
            }
            _ => return false,
        }
        true
    }

    pub fn finish(mut self, lost: &mut Lost) -> String {
        self.flush(lost);
        if self.row.is_some() {
            self.output.push_str("</row>");
        }
        self.output.push_str("</sheetData>");
        self.output
    }

    fn start_row(&mut self, mut input: Bytes) -> Option<()> {
        if self.row.is_some() {
            self.output.push_str("</row>");
        }
        let row = input.u32()?;
        self.row = Some(row);
        let style = input.u32()?;
        let height = input.u16()?;
        let [lines, flags, phonetic] = input.array()?;
        let has_style = flags & 0x40 != 0;
        let level = flags & 7;
        let is_custom = flags & 0x20 != 0;
        let is_hidden = flags & 0x10 != 0;
        Tag::new("row")
            .with("r", u64::from(row) + 1)
            .maybe("s", has_style.then_some(style))
            .on("customFormat", has_style)
            .with("ht", number(f64::from(height) / 20.0))
            .on("customHeight", is_custom)
            .on("hidden", is_hidden)
            .maybe("outlineLevel", (level != 0).then_some(level))
            .on("collapsed", flags & 8 != 0)
            .on("thickTop", lines & 1 != 0)
            .on("thickBot", lines & 2 != 0)
            .on("ph", phonetic & 1 != 0)
            .open(&mut self.output);
        Some(())
    }

    /// Начало записи ячейки: столбец, оформление и метаданные.
    fn head(&mut self, input: &mut Bytes) -> Option<(Cell, Tag)> {
        let column = input.u32()?;
        let look = input.u32()?;
        let cell = Cell::new(self.row?, column);
        let style = look & 0x00FF_FFFF;
        let metadata = self.metadata.take();
        let is_dynamic = metadata.is_some_and(|number| {
            let at = (number as usize).checked_sub(1);
            at.and_then(|at| self.dynamic.get(at)) == Some(&true)
        });
        let tag = Tag::new("c")
            .with("r", cell)
            .maybe("s", (style != 0).then_some(style))
            .on("cm", is_dynamic)
            .on("ph", look >> 24 & 1 != 0);
        Some((cell, tag))
    }

    fn plain(&mut self, record: Record) -> Option<()> {
        let mut input = record.data;
        let (cell, tag) = self.head(&mut input)?;
        let (kind, value) = match record.id {
            ids::CELL_BLANK => (None, String::new()),
            ids::CELL_RICH => {
                let text = rich::read(input, self.fonts)?;
                (Some("inlineStr"), format!("<is>{text}</is>"))
            }
            ids::CELL_STRING => {
                let text = input.string()?;
                let space = crate::xml::space(&text);
                let text = encode(&text);
                (Some("inlineStr"), format!("<is><t{space}>{text}</t></is>"))
            }
            id => value(id, &mut input)?,
        };
        // Запись таблицы данных может прийти и после обычной ячейки.
        self.pending = Some(Pending {
            cell,
            tag: tag.maybe("t", kind),
            formula: Formula::Missing,
            ready: None,
            always: false,
            value,
        });
        Some(())
    }

    fn formula(&mut self, record: Record) -> Option<()> {
        let mut input = record.data;
        let (cell, tag) = self.head(&mut input)?;
        let (kind, value) = value(record.id, &mut input)?;
        let flags = input.u16()?;
        self.pending = Some(Pending {
            cell,
            tag: tag.maybe("t", kind),
            formula: self.context.formula(&mut input, cell, false),
            ready: None,
            always: flags & 2 != 0,
            value,
        });
        Some(())
    }

    /// Общая формула, массив или таблица данных для предыдущей ячейки.
    fn owner(&mut self, record: Record) -> Option<()> {
        let pending = self.pending.as_mut()?;
        let mut input = record.data;
        let range = input.range()?;
        let cell = pending.cell;
        let mut output = String::new();
        match record.id {
            ids::ARRAY_FORMULA => {
                let always = input.u8()? & 1 != 0;
                self.arrays.push(range);
                let text = self.context.formula(&mut input, cell, false).text()?;
                Tag::new("f")
                    .with("t", "array")
                    .on("aca", always)
                    .with("ref", range)
                    .open(&mut output);
                output.push_str(&escape_text(&text));
                close("f", &mut output);
            }
            ids::SHARED_FORMULA => {
                let text = self.context.formula(&mut input, cell, false).text()?;
                let index = self.shared.len() as u32;
                self.shared.insert(cell, index);
                Tag::new("f")
                    .with("t", "shared")
                    .with("ref", range)
                    .with("si", index)
                    .open(&mut output);
                output.push_str(&escape_text(&text));
                close("f", &mut output);
            }
            _ => {
                let mut input_cell = || Some((input.u32()?, input.u32()?));
                let (first, second) = (input_cell()?, input_cell()?);
                let flags = input.u8()?;
                let [is_row, is_double, no_first, no_second] =
                    [0, 1, 2, 3].map(|bit| flags >> bit & 1 != 0);
                let place = |(row, column): (u32, u32), is_gone: bool| {
                    (!is_gone).then(|| Cell::new(row, column))
                };
                Tag::new("f")
                    .with("t", "dataTable")
                    .with("ref", range)
                    .on("dt2D", is_double)
                    .on("dtr", is_row)
                    .on("del1", no_first)
                    .on("del2", no_second)
                    .maybe("r1", place(first, no_first))
                    .maybe("r2", place(second, no_second || !is_double))
                    .empty(&mut output);
            }
        }
        pending.ready = Some(output);
        Some(())
    }

    fn flush(&mut self, lost: &mut Lost) {
        let Some(pending) = self.pending.take() else {
            return;
        };
        let mut content = String::new();
        let output = &mut content;
        if let Some(ready) = pending.ready {
            output.push_str(&ready);
        } else {
            match pending.formula {
                Formula::Text(text) => {
                    let text = escape_text(&text);
                    Tag::new("f").on("ca", pending.always).open(output);
                    let _ = write!(output, "{text}</f>");
                }
                Formula::Member(owner) => {
                    if let Some(index) = self.shared.get(&owner) {
                        Tag::new("f")
                            .with("t", "shared")
                            .with("si", index)
                            .empty(output);
                    } else if !self.arrays.iter().any(|area| area.contains(pending.cell)) {
                        lost.formula(self.sheet, pending.cell);
                    }
                }
                Formula::Missing => {}
                Formula::Unknown => lost.formula(self.sheet, pending.cell),
            }
        }
        output.push_str(&pending.value);
        pending.tag.around(&content, &mut self.output);
    }
}

/// Вид значения и тег с ним.
fn value(id: u16, input: &mut Bytes) -> Option<(Option<&'static str>, String)> {
    let (kind, text) = match id {
        ids::CELL_RK => (None, number(packed(input.u32()?))),
        ids::CELL_REAL | ids::FORMULA_NUMBER => (None, number(input.f64()?)),
        ids::CELL_BOOL | ids::FORMULA_BOOL => (Some("b"), u8::from(input.u8()? != 0).to_string()),
        ids::CELL_ERROR | ids::FORMULA_ERROR => {
            let code = error_of(input.u8()?).map_or("#VALUE!", |kind| kind.code());
            (Some("e"), code.to_owned())
        }
        ids::CELL_SHARED => (Some("s"), input.u32()?.to_string()),
        ids::FORMULA_STRING => (Some("str"), encode(&input.string()?)),
        _ => return None,
    };
    Some((kind, format!("<v>{text}</v>")))
}

/// Число в четырёх байтах: целое или старшая часть дробного, иногда
/// увеличенное в сто раз.
fn packed(raw: u32) -> f64 {
    let value = if raw & 2 != 0 {
        f64::from(raw as i32 >> 2)
    } else {
        f64::from_bits(u64::from(raw & !3) << 32)
    };
    if raw & 1 != 0 { value / 100.0 } else { value }
}

#[cfg(test)]
mod tests {
    use super::packed;

    #[test]
    fn packed_numbers_are_whole_or_fractional() {
        assert_eq!(packed((-5_i32 << 2) as u32 | 2), -5.0);
        assert_eq!(packed(12_345 << 2 | 3), 123.45);
        assert_eq!(packed((1.5_f64.to_bits() >> 32) as u32), 1.5);
    }
}
