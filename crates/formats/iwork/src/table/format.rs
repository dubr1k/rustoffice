//! Форматы ячеек Numbers в записи Excel.

use crate::file::Message;

/// Число знаков подбирается по значению.
const AUTO: u64 = 253;

/// Код формата. `None` — у Excel такого вида нет. `value` нужно там, где число
/// знаков не задано.
pub fn code(own: Message, value: f64) -> Option<String> {
    let places = |scale: f64| match own.number(2).unwrap_or(AUTO) {
        AUTO => decimals(value * scale),
        own => own.min(30) as usize,
    };
    let is_auto = own.number(2).unwrap_or(AUTO) == AUTO;
    let has_marks = own.flag(5).unwrap_or(false);
    let digits = |places: usize| {
        let whole = if has_marks { "#,##0" } else { "0" };
        match places {
            0 => whole.to_owned(),
            places => format!("{whole}.{}", "0".repeat(places)),
        }
    };
    let signed = |text: String| match own.number(4).unwrap_or(0) {
        1 => format!("{text};[Red]{text}"),
        2 => format!("{text}_);({text})"),
        3 => format!("{text}_);[Red]({text})"),
        _ => text,
    };
    Some(match own.number(1)? {
        1 | 260 => "General".to_owned(),
        256 if is_auto && !has_marks => "General".to_owned(),
        256 => signed(digits(places(1.0))),
        257 => {
            // У денег без указания два знака.
            let places = if is_auto { 2 } else { places(1.0) };
            let mark = currency(&own.text(3).unwrap_or_default());
            let text = format!("{mark}{}", digits(places));
            match own.flag(6) == Some(true) {
                true => {
                    let own = digits(places);
                    format!("_({mark}* {own}_);_({mark}* ({own});_({mark}* \"-\"??_);_(@_)")
                }
                false => signed(text),
            }
        }
        258 => signed(format!("{}%", digits(places(100.0)))),
        259 => {
            let places = if is_auto { 2 } else { places(1.0) };
            match places {
                0 => "0E+00".to_owned(),
                places => format!("0.{}E+00", "0".repeat(places)),
            }
        }
        261 | 272 => date(&own.text(14).or_else(|| own.text(18))?),
        262 => fraction(own.number(11).unwrap_or(0)).to_owned(),
        268 => duration(own),
        270 | 271 | 274 => custom(&own.text(18)?),
        _ => return None,
    })
}

/// Сколько знаков после запятой видно у числа.
fn decimals(value: f64) -> usize {
    let text = ro_calc::general_text(value);
    match text.split_once('.') {
        Some((_, tail)) if !text.contains('E') => tail.len().min(9),
        _ => 0,
    }
}

fn currency(code: &str) -> String {
    let mark = match code {
        "USD" => "$",
        "EUR" => "€",
        "GBP" => "£",
        "RUB" => "₽",
        "JPY" | "CNY" => "¥",
        "INR" => "₹",
        "KRW" => "₩",
        "UAH" => "₴",
        "KZT" => "₸",
        "TRY" => "₺",
        "ILS" => "₪",
        "VND" => "₫",
        "" => return String::new(),
        // Чужие буквы в квадратных скобках испортили бы код формата.
        other if other.bytes().all(|own| own.is_ascii_alphabetic()) => {
            return format!("[${other}]\\ ");
        }
        _ => return String::new(),
    };
    format!("[${mark}]")
}

fn fraction(accuracy: u64) -> &'static str {
    // Отрицательные значения — наибольшее число цифр знаменателя.
    match accuracy as u32 {
        2 => "# ?/2",
        4 => "# ?/4",
        8 => "# ?/8",
        16 => "# ??/16",
        10 => "# ?/10",
        100 => "# ??/100",
        0xFFFF_FFFE => "# ??/??",
        0xFFFF_FFFD => "# ???/???",
        _ => "# ?/?",
    }
}

fn duration(own: Message) -> String {
    const HOUR: u64 = 4;
    const MINUTE: u64 = 8;
    const SECOND: u64 = 16;
    const FRACTION: u64 = 32;
    let is_auto = own.flag(40).unwrap_or(false);
    let unit = |field: u64, usual: u64| match is_auto {
        true => usual,
        false => own.number(field).filter(|own| *own != 0).unwrap_or(usual),
    };
    // Недели и дни Excel подряд не считает, они становятся часами.
    let largest = unit(15, HOUR).max(HOUR);
    let smallest = unit(16, SECOND).max(largest);
    let is_compact = own.number(7).unwrap_or(0) == 0;
    let mut output = String::new();
    for (unit, text, mark) in [(HOUR, "h", "h"), (MINUTE, "m", "m"), (SECOND, "s", "s")] {
        if unit < largest || unit > smallest && !(unit == SECOND && smallest == FRACTION) {
            continue;
        }
        let is_first = output.is_empty();
        if !is_first {
            output.push(if is_compact { ':' } else { ' ' });
        }
        output.push_str(&match is_first {
            true => format!("[{text}]"),
            false => text.repeat(2),
        });
        if unit == SECOND && smallest == FRACTION {
            output.push_str(".000");
        }
        if !is_compact {
            output.push_str(&format!("\"{mark}\""));
        }
    }
    match output.is_empty() {
        true => "[h]:mm:ss".to_owned(),
        false => output,
    }
}

/// Знаки, которые в коде Excel не нуждаются в кавычках.
fn literal(output: &mut String, text: &str) {
    if text.is_empty() {
        return;
    }
    if text.chars().all(|own| " -/:.,()".contains(own)) {
        output.push_str(text);
    } else {
        output.push('"');
        output.push_str(&text.replace('"', "\"\\\"\""));
        output.push('"');
    }
}

/// Разбивает запись ICU на участки одинаковых букв и готовый текст.
fn pieces(text: &str) -> Vec<Result<(char, usize), String>> {
    let mut output: Vec<Result<(char, usize), String>> = Vec::new();
    let mut is_quoted = false;
    let mut symbols = text.chars().peekable();
    while let Some(symbol) = symbols.next() {
        let mut plain = |symbol: char| match output.last_mut() {
            Some(Err(text)) => text.push(symbol),
            _ => output.push(Err(symbol.to_string())),
        };
        if symbol == '\'' {
            // Два апострофа подряд — это сам апостроф.
            if symbols.next_if_eq(&'\'').is_some() {
                plain('\'');
            } else {
                is_quoted = !is_quoted;
            }
        } else if is_quoted || !symbol.is_ascii_alphabetic() {
            plain(symbol);
        } else {
            match output.last_mut() {
                Some(Ok((last, count))) if *last == symbol => *count += 1,
                _ => output.push(Ok((symbol, 1))),
            }
        }
    }
    output
}

/// Дата из записи ICU.
pub fn date(text: &str) -> String {
    let mut output = String::new();
    for piece in pieces(text) {
        match piece {
            Err(text) => literal(&mut output, &text),
            Ok((letter, count)) => {
                let own = match (letter, count) {
                    ('y' | 'Y' | 'u', 2) => "yy".to_owned(),
                    ('y' | 'Y' | 'u', _) => "yyyy".to_owned(),
                    ('M' | 'L', _) => "m".repeat(count.min(5)),
                    ('d', _) => "d".repeat(count.min(2)),
                    ('E' | 'e' | 'c', 1..=3) => "ddd".to_owned(),
                    ('E' | 'e' | 'c', _) => "dddd".to_owned(),
                    ('H' | 'k' | 'h' | 'K', _) => "h".repeat(count.min(2)),
                    ('m', _) => "m".repeat(count.min(2)),
                    ('s', _) => "s".repeat(count.min(2)),
                    // Доли секунды стоят после точки, которая уже записана.
                    ('S', _) => "0".repeat(count.min(3)),
                    ('a', _) => "AM/PM".to_owned(),
                    // Эпоху, неделю и квартал Excel не показывает.
                    _ => String::new(),
                };
                output.push_str(&own);
            }
        }
    }
    match output.trim() {
        "" => "yyyy-mm-dd".to_owned(),
        own => own.to_owned(),
    }
}

/// Собственный формат: та же запись, что в Excel, но кавычки одинарные.
fn custom(text: &str) -> String {
    /// Место текста ячейки.
    const TEXT: char = '\u{E421}';
    let mut output = String::new();
    let mut words = String::new();
    let mut is_quoted = false;
    for symbol in text.chars() {
        match symbol {
            '\'' => is_quoted = !is_quoted,
            TEXT => {
                literal(&mut output, &std::mem::take(&mut words));
                output.push('@');
            }
            _ if !is_quoted && "#0.,?%E+".contains(symbol) => {
                literal(&mut output, &std::mem::take(&mut words));
                output.push(symbol);
            }
            other => words.push(other),
        }
    }
    literal(&mut output, &words);
    match output.is_empty() {
        true => "General".to_owned(),
        false => output,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_change_their_notation() {
        assert_eq!(date("d MMMM y 'г.'"), "d mmmm yyyy\" г.\"");
        assert_eq!(date("EEEE, HH:mm"), "dddd, hh:mm");
        assert_eq!(date("h:mm a"), "h:mm AM/PM");
    }

    #[test]
    fn numbers_keep_places_and_signs() {
        // Два знака, разделитель тысяч, скобки у отрицательных.
        let own = [0x08, 0x80, 0x02, 0x10, 0x02, 0x20, 0x02, 0x28, 0x01];
        let own = code(Message::new(&own), 1.0).unwrap();
        assert_eq!(own, "#,##0.00_);(#,##0.00)");
        let percent = [0x08, 0x82, 0x02, 0x10, 0xFD, 0x01];
        assert_eq!(code(Message::new(&percent), 0.125).unwrap(), "0.0%");
        assert_eq!(custom("#,##0 'шт.'"), "#,##0\" шт.\"");
    }
}
