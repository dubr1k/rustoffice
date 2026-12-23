//! Лист книги таблицей в тексте.

use ro_calc::syntax::FormulaLocale as _;
use ro_calc::{Cell, CellKey, SheetId, Value};
use ro_i18n::Language;
use ro_sheets::Workbook;

use crate::DelimitedError;
use crate::records::records;

/// Готовый файл.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Written {
    pub bytes: Vec<u8>,
    /// Вместо формул записаны их значения.
    pub has_formulas: bool,
}

/// Значения листа в UTF-8. Метка в начале нужна Excel: без неё он читает файл
/// в кодировке системы.
pub fn write(
    workbook: &Workbook,
    sheet: SheetId,
    delimiter: char,
    language: Language,
) -> Result<Written, DelimitedError> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut has_formulas = false;
    if let Some(data) = workbook.book.sheet(sheet)
        && !data.is_empty()
    {
        let last = data.extent();
        rows = vec![Vec::new(); last.row as usize + 1];
        let mut cells: Vec<(Cell, &Value)> = data.values().collect();
        cells.sort_unstable_by_key(|(cell, _)| (cell.row, cell.column));
        for (cell, value) in cells {
            let row = &mut rows[cell.row as usize];
            row.resize(cell.column as usize, String::new());
            let key = CellKey::new(sheet, cell);
            row.push(shown(workbook, key, value, language));
        }
        let width = rows.iter().map(Vec::len).max().unwrap_or(0);
        rows.iter_mut()
            .for_each(|row| row.resize(width, String::new()));
        has_formulas = data.formulas().next().is_some();
    }
    let mut text = String::new();
    for row in &rows {
        for (index, field) in row.iter().enumerate() {
            if index > 0 {
                text.push(delimiter);
            }
            quote(&mut text, field, delimiter);
        }
        text.push_str("\r\n");
    }
    if records(&text, delimiter)? != rows {
        return Err(DelimitedError::Verification);
    }
    Ok(Written {
        bytes: [b"\xEF\xBB\xBF", text.as_bytes()].concat(),
        has_formulas,
    })
}

/// Число записывается полностью, даже если в ячейке показана его часть. Вид
/// из ячейки сохраняется, когда он не теряет точности: так остаются ведущие
/// нули кода и дата.
fn shown(workbook: &Workbook, key: CellKey, value: &Value, language: Language) -> String {
    let format = &workbook.format(key).number;
    let date_1904 = workbook.book.settings.date_1904;
    let text = format.render(value, language, date_1904).text;
    let Value::Number(number) = value else {
        return text;
    };
    if format.is_date() && !text.starts_with('#') {
        return text;
    }
    let whole = ro_calc::coerce::localized_number(*number, language);
    let is_plain =
        |symbol: char| symbol.is_ascii_digit() || symbol == '-' || language.decimal() == symbol;
    let is_same = text.chars().all(is_plain)
        && ro_calc::coerce::parse_number(&text, language) == Some(*number);
    match is_same {
        true => text,
        false => whole,
    }
}

fn quote(output: &mut String, field: &str, delimiter: char) {
    let is_special = |symbol: char| symbol == delimiter || matches!(symbol, '"' | '\r' | '\n');
    if field.contains(is_special) || field.trim() != field {
        output.push('"');
        output.push_str(&field.replace('"', "\"\""));
        output.push('"');
    } else {
        output.push_str(field);
    }
}
