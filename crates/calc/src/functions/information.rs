//! Сведения о значениях, ячейках и среде.

use super::Row;
use crate::address::{CellKey, column_name};
use crate::eval::Call;
use crate::value::{Array, ErrorKind, Value};

type Output = Result<Value, ErrorKind>;

pub(super) const TABLE: &[Row] = &[
    ("ISBLANK", "s", |c| {
        Ok(Value::Bool(matches!(c.raw(0), Value::Blank)))
    }),
    ("ISERR", "s", |c| {
        Ok(Value::Bool(
            matches!(c.raw(0), Value::Error(kind) if *kind != ErrorKind::Na),
        ))
    }),
    ("ISERROR", "s", |c| Ok(Value::Bool(c.raw(0).is_error()))),
    ("ISNA", "s", |c| {
        Ok(Value::Bool(matches!(c.raw(0), Value::Error(ErrorKind::Na))))
    }),
    ("ISLOGICAL", "s", |c| {
        Ok(Value::Bool(matches!(c.raw(0), Value::Bool(_))))
    }),
    ("ISNUMBER", "s", |c| {
        Ok(Value::Bool(matches!(c.raw(0), Value::Number(_))))
    }),
    ("ISTEXT", "s", |c| {
        Ok(Value::Bool(matches!(c.raw(0), Value::Text(_))))
    }),
    ("ISNONTEXT", "s", |c| {
        Ok(Value::Bool(!matches!(c.raw(0), Value::Text(_))))
    }),
    ("ISREF", "r", |c| {
        Ok(Value::Bool(matches!(c.raw(0), Value::Reference(_))))
    }),
    ("ISEVEN", "s", |c| {
        Ok(Value::Bool(number_only(c)?.trunc() % 2.0 == 0.0))
    }),
    ("ISODD", "s", |c| {
        Ok(Value::Bool(number_only(c)?.trunc() % 2.0 != 0.0))
    }),
    ("ISFORMULA", "r", |c| {
        each_cell(c, |c, key| {
            Value::Bool(c.evaluator.book.formula(key).is_some())
        })
    }),
    ("FORMULATEXT", "r", |c| {
        each_cell(c, |c, key| {
            let language = c.language();
            match c.evaluator.book.formula(key) {
                Some(formula) => Value::from(formula.display(language)),
                None => Value::Error(ErrorKind::Na),
            }
        })
    }),
    ("N", "r", |c| {
        Ok(match c.value(0) {
            Value::Number(number) => Value::Number(number),
            Value::Bool(flag) => Value::Number(f64::from(u8::from(flag))),
            Value::Error(kind) => return Err(kind),
            _ => Value::Number(0.0),
        })
    }),
    ("NA", "", |_| Err(ErrorKind::Na)),
    ("TYPE", "r", |c| {
        let value = match c.raw(0) {
            Value::Reference(areas) if areas.len() == 1 && areas[0].range.is_single() => c.value(0),
            other => other.clone(),
        };
        Ok(Value::Number(match value {
            Value::Text(_) => 2.0,
            Value::Bool(_) => 4.0,
            Value::Error(_) => 16.0,
            Value::Array(_) | Value::Reference(_) => 64.0,
            Value::Lambda(_) | Value::Rich(_) => 128.0,
            _ => 1.0,
        }))
    }),
    ("ERROR.TYPE", "s", |c| match c.raw(0) {
        Value::Error(kind) => Ok(Value::Number(f64::from(kind.number()))),
        _ => Err(ErrorKind::Na),
    }),
    ("SHEET", "r?", sheet),
    ("SHEETS", "r?", |c| {
        Ok(Value::Number(if c.is_missing(0) {
            c.evaluator.book.sheets().len() as f64
        } else {
            let areas = c.areas(0)?;
            let mut sheets: Vec<_> = areas.iter().map(|area| area.sheet).collect();
            sheets.dedup();
            sheets.len() as f64
        }))
    }),
    ("CELL", "sr?", cell),
    ("INFO", "s", info),
];

/// ISEVEN и ISODD не принимают логические значения.
fn number_only(call: &mut Call<'_, '_>) -> Result<f64, ErrorKind> {
    match call.raw(0) {
        Value::Bool(_) => Err(ErrorKind::Value),
        _ => call.number(0),
    }
}

fn each_cell(
    call: &mut Call<'_, '_>,
    make: impl Fn(&mut Call<'_, '_>, CellKey) -> Value,
) -> Output {
    let area = call.area(0)?;
    let area = call.evaluator.clip(area);
    let range = area.range;
    if range.is_single() {
        return Ok(make(call, CellKey::new(area.sheet, range.start)));
    }
    let cells: Vec<Value> = range
        .cells()
        .map(|cell| make(call, CellKey::new(area.sheet, cell)))
        .collect();
    Ok(Value::array(Array::new(
        range.rows() as usize,
        range.columns() as usize,
        cells,
    )))
}

fn sheet(call: &mut Call<'_, '_>) -> Output {
    let book = call.evaluator.book;
    let position = |found: Option<usize>| match found {
        Some(index) => Ok(Value::Number(index as f64 + 1.0)),
        None => Err(ErrorKind::Na),
    };
    let sheet = match call.raw(0) {
        Value::Missing => call.home().sheet,
        Value::Reference(areas) => areas[0].sheet,
        _ => {
            let name = call.text(0)?.to_lowercase();
            return position(
                book.sheets()
                    .iter()
                    .position(|sheet| sheet.name.to_lowercase() == name),
            );
        }
    };
    position(book.sheets().iter().position(|known| known.id == sheet))
}

fn cell(call: &mut Call<'_, '_>) -> Output {
    let kind = call.text(0)?.to_lowercase();
    let area = if call.is_missing(1) {
        None
    } else {
        Some(call.area(1)?)
    };
    let key = area.map_or(call.home(), |area| {
        CellKey::new(area.sheet, area.range.start)
    });
    // Названия сведений принимаются на обоих языках.
    Ok(match kind.as_str() {
        "address" | "адрес" => Value::from(format!(
            "${}${}",
            column_name(key.cell.column),
            key.cell.row + 1
        )),
        "col" | "столбец" => Value::Number(f64::from(key.cell.column) + 1.0),
        "row" | "строка" => Value::Number(f64::from(key.cell.row) + 1.0),
        "contents" | "содержимое" => call.evaluator.read(key),
        "type" | "тип" => {
            let kind = match call.evaluator.read(key) {
                Value::Blank => "b",
                Value::Text(_) => "l",
                _ => "v",
            };
            Value::from(kind)
        }
        "width" | "ширина" | "format" | "формат" | "color" | "цвет" | "parentheses" | "скобки"
        | "prefix" | "префикс" | "protect" | "защита" | "filename" | "имяфайла" =>
        {
            // Эти сведения принадлежат оформлению и файлу, движок их не хранит.
            call.evaluator.unsupported("CELL")
        }
        _ => return Err(ErrorKind::Value),
    })
}

fn info(call: &mut Call<'_, '_>) -> Output {
    let kind = call.text(0)?.to_lowercase();
    let book = call.evaluator.book;
    Ok(match kind.as_str() {
        "numfile" | "числофайлов" => Value::Number(book.sheets().len() as f64),
        "recalc" | "перевычислить" => {
            let manual = book.settings.mode == crate::CalculationMode::Manual;
            Value::from(match (call.language(), manual) {
                (ro_i18n::Language::Russian, true) => "Вручную",
                (ro_i18n::Language::Russian, false) => "Автоматически",
                (ro_i18n::Language::English, true) => "Manual",
                (ro_i18n::Language::English, false) => "Automatic",
            })
        }
        "release" | "версия" => Value::from("16.0"),
        "origin" | "источник" => Value::from("$A:$A$1"),
        "system" | "система" => Value::from(if cfg!(target_os = "macos") {
            "mac"
        } else {
            "pcdos"
        }),
        "directory" | "каталог" | "osversion" | "версияос" => {
            call.evaluator.unsupported("INFO")
        }
        _ => return Err(ErrorKind::Value),
    })
}
