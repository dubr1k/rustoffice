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
    let mut text = String::from("\u{feff}");
    let mut has_formulas = false;
    if let Some(data) = workbook.book.sheet(sheet)
        && !data.is_empty()
    {
        let last = data.extent();
        let mut cells: Vec<(Cell, &Value)> = data.values().collect();
        cells.sort_unstable_by_key(|(cell, _)| (cell.row, cell.column));
        let width = cells
            .iter()
            .map(|(cell, _)| cell.column as usize + 1)
            .max()
            .unwrap_or(0);
        let mut cells = cells.into_iter().peekable();
        let mut row = Vec::new();
        for row_index in 0..=last.row {
            row.clear();
            while cells.peek().is_some_and(|(cell, _)| cell.row == row_index) {
                let (cell, value) = cells.next().unwrap();
                row.resize(cell.column as usize, String::new());
                row.push(shown(workbook, CellKey::new(sheet, cell), value, language));
            }
            row.resize(width, String::new());
            let start = text.len();
            for (index, field) in row.iter().enumerate() {
                if index > 0 {
                    text.push(delimiter);
                }
                quote(
                    &mut text,
                    field,
                    delimiter,
                    row_index == 0 && index == 0 && field.starts_with("sep="),
                );
            }
            text.push_str("\r\n");
            let written = &text[start..];
            if (row_index == 0 && crate::records::declared(written).is_some())
                || records(written, delimiter)? != std::slice::from_ref(&row)
            {
                return Err(DelimitedError::Verification);
            }
        }
        has_formulas = data.formulas().next().is_some();
    }
    Ok(Written {
        bytes: text.into_bytes(),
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

fn quote(output: &mut String, field: &str, delimiter: char, force: bool) {
    let is_special = |symbol: char| symbol == delimiter || matches!(symbol, '"' | '\r' | '\n');
    if force || field.contains(is_special) || field.trim() != field {
        output.push('"');
        output.push_str(&field.replace('"', "\"\""));
        output.push('"');
    } else {
        output.push_str(field);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sparse_export() {
        let mut book = Workbook::with_sheet("Data").unwrap();
        let sheet = book.first_sheet().unwrap();
        book.book
            .load_value(CellKey::new(sheet, Cell::new(0, 0)), Value::text("a"))
            .unwrap();
        book.book
            .load_value(CellKey::new(sheet, Cell::new(4095, 255)), Value::text("z"))
            .unwrap();
        let written = write(&book, sheet, ',', Language::Russian).unwrap();
        let mut expected = String::from("\u{feff}");
        for row in 0..4096 {
            if row == 0 {
                expected.push('a');
            }
            for _ in 0..255 {
                expected.push(',');
            }
            if row == 4095 {
                expected.push('z');
            }
            expected.push_str("\r\n");
        }
        assert_eq!(written.bytes, expected.into_bytes());
    }

    #[test]
    fn empty_and_quoted_export() {
        let mut book = Workbook::with_sheet("Data").unwrap();
        let sheet = book.first_sheet().unwrap();
        assert_eq!(
            write(&book, sheet, ',', Language::Russian).unwrap().bytes,
            b"\xef\xbb\xbf"
        );
        book.book
            .load_value(
                CellKey::new(sheet, Cell::new(0, 0)),
                Value::text("a\n\"b\""),
            )
            .unwrap();
        assert_eq!(
            write(&book, sheet, ',', Language::Russian).unwrap().bytes,
            b"\xef\xbb\xbf\"a\n\"\"b\"\"\"\r\n"
        );
    }
}
