//! Значения ячеек.

use ro_calc::datetime::{Date, to_serial};
use ro_calc::{ErrorKind, Value};
use ro_codecs::xml::NodeId;

use super::Reader;

/// Номер дня от 30 декабря 1899 года.
pub(super) fn day(text: &str) -> Option<f64> {
    let mut parts = text.trim().splitn(3, '-');
    let date = Date {
        year: parts.next()?.parse().ok()?,
        month: parts.next()?.parse().ok()?,
        day: parts.next()?.get(..2)?.parse().ok()?,
    };
    let is_known = (1..=12).contains(&date.month)
        && (1..=ro_calc::datetime::days_in_month(date.year, date.month)).contains(&date.day);
    let start = date.year == 1899 && date.month == 12 && date.day == 30;
    if start {
        return Some(0.0);
    }
    // Раньше 1900 года календаря Excel нет: такая дата остаётся текстом.
    (is_known && (1900..=9999).contains(&date.year)).then(|| to_serial(date))
}

/// Дата со временем: `2026-12-22T10:30:00`.
fn moment(text: &str) -> Option<f64> {
    let (date, time) = text.split_once('T').unwrap_or((text, ""));
    let mut clock = time.trim_end_matches('Z').split(':');
    let mut next = |size: f64| {
        let part = clock.next().filter(|part| !part.is_empty());
        part.map_or(Some(0.0), |part| Some(part.parse::<f64>().ok()? / size))
    };
    let time = next(24.0)? + next(1440.0)? + next(86_400.0)?;
    Some(day(date)? + time)
}

/// Длительность вида `PT12H30M15.5S` в сутках.
fn duration(text: &str) -> Option<f64> {
    let (sign, rest) = match text.trim().strip_prefix('-') {
        Some(rest) => (-1.0, rest),
        None => (1.0, text.trim()),
    };
    let mut total = 0.0;
    let mut number = String::new();
    let mut is_time = false;
    for symbol in rest.strip_prefix('P')?.chars() {
        let size = match (symbol, is_time) {
            ('T', _) => {
                is_time = true;
                continue;
            }
            ('D', false) => 1.0,
            ('H', true) => 24.0,
            ('M', true) => 1440.0,
            ('S', true) => 86_400.0,
            _ => {
                number.push(symbol);
                continue;
            }
        };
        total += number.parse::<f64>().ok()? / size;
        number.clear();
    }
    number.is_empty().then_some(sign * total)
}

impl Reader<'_> {
    /// Значение без текста. `None` — его нужно взять из абзацев ячейки.
    pub(super) fn value(&self, node: NodeId, text: &str) -> Option<Value> {
        let part = self.part;
        let get = |name: &str| part.attribute(node, name);
        if get("calcext:value-type").as_deref() == Some("error") {
            return Some(Value::Error(error(text)));
        }
        let number =
            |text: String| Some(text.trim().parse::<f64>().ok()?).filter(|own| own.is_finite());
        let value = match get("office:value-type")?.as_str() {
            "float" | "percentage" | "currency" => number(get("office:value")?)?,
            "date" => moment(&get("office:date-value")?)? + self.epoch,
            "time" => duration(&get("office:time-value")?)?,
            "boolean" => return Some(Value::Bool(part.flag(node, "office:boolean-value"))),
            _ => return get("office:string-value").map(Value::text),
        };
        Some(Value::Number(value))
    }
}

/// Ошибка по её тексту. Собственные ошибки LibreOffice вида `Err:504` в Excel
/// ближе всего к #ЗНАЧ!.
fn error(text: &str) -> ErrorKind {
    let text = text.trim();
    let known = ErrorKind::parse(text);
    known.unwrap_or(match text {
        "Err:502" | "Err:503" => ErrorKind::Num,
        "Err:508" | "Err:509" | "Err:511" => ErrorKind::Value,
        "Err:524" => ErrorKind::Ref,
        "Err:525" => ErrorKind::Name,
        "Err:532" => ErrorKind::Div0,
        _ => ErrorKind::Value,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moments_become_numbers() {
        assert_eq!(day("1899-12-30"), Some(0.0));
        assert_eq!(day("2026-12-22"), Some(46_378.0));
        assert_eq!(day("1904-01-01"), Some(1462.0));
        assert_eq!(moment("2026-12-22T12:00:00"), Some(46_378.5));
        assert_eq!(moment("2026-13-22"), None);
        assert_eq!(duration("PT36H30M00S"), Some(36.5 / 24.0));
        assert_eq!(duration("-PT12H"), Some(-0.5));
        assert_eq!(duration("12:00"), None);
    }
}
