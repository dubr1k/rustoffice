//! Лист книги из записей.

use std::collections::{BTreeMap, HashMap};

use ro_calc::{Cell, CellKey, MAX_COLUMNS, MAX_ROWS};
use ro_codecs::charset::Charset;
use ro_i18n::Language;
use ro_sheets::{CellFormat, NumberFormat, StyleId, Workbook};

use crate::cell::Reading;
use crate::records::{declared, guess, records};
use crate::{DelimitedError, Dialect, Options};

/// Ширина столбца в пунктах: знак основного шрифта и поля ячейки.
const LETTER: f64 = 5.6;
const PADDING: f64 = 9.0;
/// Длинный текст столбец шире этого не делает.
const WIDEST: usize = 48;
/// По стольким строкам подбирается ширина.
const MEASURED: usize = 1000;

/// Заполняет первый лист пустой книги.
pub fn fill(
    workbook: &mut Workbook,
    bytes: &[u8],
    options: Options,
    language: Language,
) -> Result<Dialect, DelimitedError> {
    let charset = options.charset.unwrap_or_else(|| Charset::detect(bytes));
    let (text, has_damage) = charset.decode(bytes);
    if text.contains('\0') {
        return Err(DelimitedError::Binary);
    }
    let (found, body) = match declared(&text) {
        Some((delimiter, rest)) => (Some(delimiter), rest),
        None => (None, &*text),
    };
    let delimiter = options.delimiter.or(found);
    let delimiter = delimiter.unwrap_or_else(|| guess(body));
    let records = records(body, delimiter)?;
    let columns = records.iter().map(Vec::len).max().unwrap_or(0);
    if records.len() > MAX_ROWS as usize || columns > MAX_COLUMNS as usize {
        return Err(DelimitedError::TooLarge {
            rows: records.len(),
            columns,
        });
    }
    let rules = Reading {
        language,
        has_commas: delimiter == ',',
        is_text: options.is_text,
    };
    let dialect = Dialect {
        charset,
        delimiter,
        is_text: options.is_text,
        has_damage,
    };
    let Some(sheet) = workbook.first_sheet() else {
        return Ok(dialect);
    };
    let mut known: HashMap<String, StyleId> = HashMap::new();
    let mut styles = BTreeMap::new();
    let mut widest = vec![0; columns];
    for (row, record) in (0_u32..).zip(&records) {
        for (column, text) in (0_u32..).zip(record) {
            let Some((value, format)) = rules.entry(text) else {
                continue;
            };
            let cell = Cell::new(row, column);
            workbook.book.load_value(CellKey::new(sheet, cell), value)?;
            if let Some(code) = format {
                let formats = &mut workbook.formats;
                let style = *known.entry(code).or_insert_with_key(|code| {
                    formats.push(CellFormat {
                        number: NumberFormat::new(code),
                        ..formats[0].clone()
                    });
                    StyleId(formats.len() as u32 - 1)
                });
                styles.insert(cell, style);
            }
            if (row as usize) < MEASURED {
                let longest = text.lines().map(|line| line.chars().count()).max();
                let width = &mut widest[column as usize];
                *width = longest.unwrap_or(0).max(*width);
            }
        }
    }
    let layouts = &mut workbook.layouts;
    if let Some(layout) = layouts.iter_mut().find(|layout| layout.id == sheet) {
        layout.styles = styles;
        for (column, letters) in (0_u32..).zip(widest) {
            let width = letters.min(WIDEST) as f64 * LETTER + PADDING;
            if width > layout.default_width {
                layout.widths.insert(column, width);
            }
        }
    }
    Ok(dialect)
}
