//! Пересчёт валют, заменённых евро, по закреплённым курсам.

use super::Row;
use crate::eval::Call;
use crate::numeric;
use crate::value::{ErrorKind, Value};

pub(super) const TABLE: &[Row] = &[("EUROCONVERT", "ssss?s?", convert)];

/// Код, единиц за евро, знаков в расчёте.
const RATES: &[(&str, f64, i32)] = &[
    ("EUR", 1.0, 2),
    ("BEF", 40.3399, 0),
    ("LUF", 40.3399, 0),
    ("DEM", 1.95583, 2),
    ("ESP", 166.386, 0),
    ("FRF", 6.55957, 2),
    ("IEP", 0.787564, 2),
    ("ITL", 1936.27, 0),
    ("NLG", 2.20371, 2),
    ("ATS", 13.7603, 2),
    ("PTE", 200.482, 0),
    ("FIM", 5.94573, 2),
    ("GRD", 340.750, 0),
    ("SIT", 239.640, 2),
];

fn convert(call: &mut Call<'_, '_>) -> Result<Value, ErrorKind> {
    let amount = call.number(0)?;
    let mut sides = [(1.0, 2); 2];
    for (index, side) in sides.iter_mut().enumerate() {
        let code = call.text(index + 1)?.trim().to_uppercase();
        let (_, rate, places) = RATES
            .iter()
            .find(|known| known.0 == code)
            .ok_or(ErrorKind::Value)?;
        *side = (*rate, *places);
    }
    let full = call.bool_or(3, false)?;
    let [(from, _), (to, places)] = sides;
    if from == to {
        return Ok(Value::number(amount));
    }
    let mut euro = amount / from;
    if !call.is_missing(4) {
        let digits = call.integer(4)?;
        if !(3..=15).contains(&digits) {
            return Err(ErrorKind::Value);
        }
        euro = numeric::round(euro, digits as i32);
    }
    let result = euro * to;
    Ok(Value::number(if full {
        result
    } else {
        numeric::round(result, places)
    }))
}
