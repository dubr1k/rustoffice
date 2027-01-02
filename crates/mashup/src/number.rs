//! Запись и чтение чисел.

use crate::culture::Culture;

/// Число без потери точности: `0.1`, `1E+20`.
pub fn number_text(number: f64) -> String {
    if number.is_nan() {
        return "NaN".to_owned();
    }
    if number.is_infinite() {
        return if number > 0.0 {
            "Infinity"
        } else {
            "-Infinity"
        }
        .to_owned();
    }
    if number == 0.0 {
        return "0".to_owned();
    }
    let size = number.abs();
    if (1e-5..1e15).contains(&size) {
        return number.to_string();
    }
    let text = format!("{number:E}");
    match text.split_once('E') {
        Some((digits, power)) => {
            let value: i32 = power.parse().unwrap_or(0);
            let sign = if value < 0 { '-' } else { '+' };
            format!("{digits}E{sign}{:02}", value.abs())
        }
        None => text,
    }
}

pub fn localized(number: f64, culture: &Culture) -> String {
    let text = number_text(number);
    if culture.decimal == '.' {
        text
    } else {
        text.replace('.', &culture.decimal.to_string())
    }
}

/// Читает число по правилам региона. Понимает разряды, проценты, скобки
/// вместо минуса, показатель степени и знак валюты.
pub fn parse(text: &str, culture: &Culture) -> Option<f64> {
    let mut text = text.trim();
    match text {
        "NaN" => return Some(f64::NAN),
        "Infinity" | "∞" => return Some(f64::INFINITY),
        "-Infinity" | "-∞" => return Some(f64::NEG_INFINITY),
        _ => {}
    }
    let mut is_negative = false;
    if let Some(inner) = text.strip_prefix('(').and_then(|own| own.strip_suffix(')')) {
        is_negative = true;
        text = inner.trim();
    }
    let mut is_percent = false;
    if let Some(rest) = text.strip_suffix('%') {
        is_percent = true;
        text = rest.trim_end();
    }
    let money = ['$', '€', '₽', '£', '¥', '₴', '₸'];
    for _ in 0..2 {
        if let Some(rest) = text.strip_prefix(['-', '−']) {
            if is_negative {
                return None;
            }
            is_negative = true;
            text = rest.trim_start();
        } else if let Some(rest) = text.strip_prefix('+') {
            text = rest.trim_start();
        }
        text = text.trim_start_matches(money).trim();
        text = text.trim_end_matches(money).trim_end();
    }
    let is_group = |letter: char| {
        letter == culture.group
            || (matches!(culture.group, '\u{a0}' | '\u{202f}')
                && matches!(letter, ' ' | '\u{a0}' | '\u{202f}'))
    };
    let mut plain = String::with_capacity(text.len());
    let (mut has_digit, mut has_decimal, mut in_power) = (false, false, false);
    let mut letters = text.chars().peekable();
    while let Some(letter) = letters.next() {
        match letter {
            '0'..='9' => {
                has_digit = true;
                plain.push(letter);
            }
            _ if letter == culture.decimal && !has_decimal && !in_power => {
                has_decimal = true;
                plain.push('.');
            }
            // Разряды стоят между цифрами целой части.
            _ if is_group(letter) && has_digit && !has_decimal && !in_power => {
                if !letters.peek().is_some_and(char::is_ascii_digit) {
                    return None;
                }
            }
            'e' | 'E' if has_digit && !in_power => {
                in_power = true;
                plain.push('e');
                if let Some(sign) = letters.next_if(|next| matches!(next, '+' | '-')) {
                    plain.push(sign);
                }
                if !letters.peek().is_some_and(char::is_ascii_digit) {
                    return None;
                }
            }
            _ => return None,
        }
    }
    if !has_digit {
        return None;
    }
    let value: f64 = plain.parse().ok()?;
    let value = if is_percent { value / 100.0 } else { value };
    Some(if is_negative { -value } else { value })
}

/// Округление половины к чётному, как `Number.Round` по умолчанию.
pub fn round(number: f64, digits: i32, half: impl Fn(f64) -> f64) -> f64 {
    if !number.is_finite() || digits > 300 {
        return number;
    }
    let scale = 10f64.powi(digits.abs());
    let scaled = if digits >= 0 {
        number * scale
    } else {
        number / scale
    };
    if !scaled.is_finite() {
        return number;
    }
    // 1.005 · 100 в f64 меньше 100,5. Пятнадцать знаков возвращают половину.
    let scaled: f64 = format!("{scaled:.14e}").parse().unwrap_or(scaled);
    let rounded = half(scaled);
    if digits >= 0 {
        rounded / scale
    } else {
        rounded * scale
    }
}

/// Формат .NET: буква с точностью или шаблон `#,##0.00`.
pub fn format(number: f64, pattern: &str, culture: &Culture) -> Option<String> {
    let mut letters = pattern.chars();
    let first = letters.next();
    let digits = letters.as_str();
    if let Some(letter) = first
        && letter.is_ascii_alphabetic()
        && digits.len() <= 2
        && digits.chars().all(|digit| digit.is_ascii_digit())
    {
        let places: Option<usize> = digits.parse().ok();
        return standard(number, letter, places, culture);
    }
    if pattern.is_empty() {
        return Some(localized(number, culture));
    }
    Some(custom(number, pattern, culture))
}

/// Целая часть с разрядами и дробь заданной длины.
fn fixed(number: f64, places: usize, grouped: bool, culture: &Culture) -> String {
    let rounded = round(number.abs(), places as i32, f64::round);
    let text = format!("{rounded:.places$}");
    let (whole, part) = text.split_once('.').unwrap_or((&text, ""));
    let mut output = String::new();
    if number < 0.0 && rounded != 0.0 {
        output.push('-');
    }
    push_whole(&mut output, whole, grouped, culture);
    if !part.is_empty() {
        output.push(culture.decimal);
        output.push_str(part);
    }
    output
}

fn push_whole(output: &mut String, whole: &str, grouped: bool, culture: &Culture) {
    for (at, digit) in whole.chars().enumerate() {
        if grouped && at > 0 && (whole.len() - at).is_multiple_of(3) {
            output.push(culture.group);
        }
        output.push(digit);
    }
}

fn standard(number: f64, letter: char, places: Option<usize>, culture: &Culture) -> Option<String> {
    Some(match letter.to_ascii_uppercase() {
        'D' => {
            if number.fract() != 0.0 {
                return None;
            }
            let sign = if number < 0.0 { "-" } else { "" };
            format!(
                "{sign}{:0>width$}",
                number.abs().to_string(),
                width = places.unwrap_or(1)
            )
        }
        'F' => fixed(number, places.unwrap_or(2), false, culture),
        'N' => fixed(number, places.unwrap_or(2), true, culture),
        'P' => {
            let text = fixed(number * 100.0, places.unwrap_or(2), true, culture);
            let gap = if culture.tag.starts_with("en") {
                ""
            } else {
                "\u{a0}"
            };
            format!("{text}{gap}%")
        }
        'C' => {
            let text = fixed(number.abs(), places.unwrap_or(2), true, culture);
            let sign = if number < 0.0 { "-" } else { "" };
            match culture.tag {
                "en-US" => format!("{sign}${text}"),
                "en-GB" => format!("{sign}£{text}"),
                "ru-RU" => format!("{sign}{text}\u{a0}₽"),
                "de-DE" | "fr-FR" | "es-ES" | "it-IT" => format!("{sign}{text}\u{a0}€"),
                _ => return None,
            }
        }
        'G' | 'R' => match places.filter(|places| *places > 0) {
            Some(places) => {
                let short: f64 = format!("{number:.*e}", places - 1).parse().ok()?;
                localized(short, culture)
            }
            None => localized(number, culture),
        },
        'E' => {
            let text = format!("{number:.*E}", places.unwrap_or(6));
            let (digits, power) = text.split_once('E')?;
            let power: i32 = power.parse().ok()?;
            let sign = if power < 0 { '-' } else { '+' };
            let digits = digits.replace('.', &culture.decimal.to_string());
            format!("{digits}{letter}{sign}{:03}", power.abs())
        }
        'X' => {
            if number.fract() != 0.0 {
                return None;
            }
            let width = places.unwrap_or(1);
            let value = number as i64;
            if letter == 'X' {
                format!("{value:0width$X}")
            } else {
                format!("{value:0width$x}")
            }
        }
        _ => return None,
    })
}

enum Piece {
    Digit(char),
    Text(char),
}

fn custom(number: f64, pattern: &str, culture: &Culture) -> String {
    let sections = sections(pattern);
    let (pattern, number) = match sections.len() {
        0 | 1 => (pattern, number),
        _ if number < 0.0 && !sections[1].is_empty() => (sections[1], -number),
        count if number == 0.0 && count > 2 => (sections[2], number),
        _ => (sections[0], number),
    };
    let mut before = Vec::new();
    let mut after = Vec::new();
    let (mut seen_point, mut grouped, mut percent) = (false, false, 1.0);
    let mut letters = pattern.chars();
    while let Some(letter) = letters.next() {
        let side = if seen_point { &mut after } else { &mut before };
        match letter {
            '0' | '#' => side.push(Piece::Digit(letter)),
            '.' if !seen_point => seen_point = true,
            ',' => grouped = true,
            '%' => {
                percent = 100.0;
                side.push(Piece::Text('%'));
            }
            '\\' => side.extend(letters.next().map(Piece::Text)),
            '"' | '\'' => {
                for inner in letters.by_ref().take_while(|own| *own != letter) {
                    side.push(Piece::Text(inner));
                }
            }
            _ => side.push(Piece::Text(letter)),
        }
    }
    let count = |side: &[Piece], only: Option<char>| {
        side.iter()
            .filter(
                |own| matches!(own, Piece::Digit(mark) if only.is_none_or(|only| *mark == only)),
            )
            .count()
    };
    let places = count(&after, None);
    let needed = after
        .iter()
        .filter(|own| matches!(own, Piece::Digit(_)))
        .enumerate()
        .filter(|(_, own)| matches!(own, Piece::Digit('0')))
        .map(|(at, _)| at + 1)
        .last()
        .unwrap_or(0);
    let rounded = round(number.abs() * percent, places as i32, f64::round);
    let text = format!("{rounded:.places$}");
    let (whole, part) = text.split_once('.').unwrap_or((&text, ""));
    let mut part = part.to_owned();
    while part.len() > needed && part.ends_with('0') {
        part.pop();
    }
    let least = count(&before, Some('0'));
    let whole = if whole == "0" { "" } else { whole };
    let whole = format!("{whole:0>least$}");
    let mut digits = String::new();
    push_whole(&mut digits, &whole, grouped, culture);

    let mut output = String::new();
    if number < 0.0 && rounded != 0.0 {
        output.push('-');
    }
    // Цифры целой части встают на место первого знака шаблона, остальные
    // знаки шаблона уже учтены в ширине.
    let total = count(&before, None);
    if total > 1 && before.iter().any(|own| matches!(own, Piece::Text(_))) && !grouped {
        // Шаблон вида `000-00-00`: цифры раздаются справа.
        let mut supply: Vec<char> = digits.chars().collect();
        let mut reversed = Vec::new();
        let mut left = total;
        for piece in before.iter().rev() {
            match piece {
                Piece::Text(letter) => reversed.push(*letter),
                Piece::Digit(_) => {
                    left -= 1;
                    reversed.extend(supply.pop());
                    if left == 0 {
                        reversed.extend(supply.drain(..).rev());
                    }
                }
            }
        }
        output.extend(reversed.into_iter().rev());
    } else {
        let mut is_placed = false;
        for piece in &before {
            match piece {
                Piece::Text(letter) => output.push(*letter),
                Piece::Digit(_) if !is_placed => {
                    is_placed = true;
                    output.push_str(&digits);
                }
                Piece::Digit(_) => {}
            }
        }
        if !is_placed {
            output.push_str(&digits);
        }
    }
    if !part.is_empty() {
        output.push(culture.decimal);
    }
    let mut supply = part.chars();
    for piece in &after {
        match piece {
            Piece::Digit(_) => output.extend(supply.next()),
            Piece::Text(letter) => output.push(*letter),
        }
    }
    output
}

/// Части шаблона для положительных, отрицательных чисел и нуля.
fn sections(pattern: &str) -> Vec<&str> {
    let mut output = Vec::new();
    let (mut start, mut quote) = (0, None);
    for (at, letter) in pattern.char_indices() {
        match letter {
            '"' | '\'' if quote.is_none() => quote = Some(letter),
            _ if quote == Some(letter) => quote = None,
            ';' if quote.is_none() => {
                output.push(&pattern[start..at]);
                start = at + 1;
            }
            _ => {}
        }
    }
    output.push(&pattern[start..]);
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    fn culture(tag: &str) -> &'static Culture {
        Culture::find(tag).expect("регион")
    }

    #[test]
    fn numbers_follow_the_culture() {
        for (text, tag, value) in [
            ("1,234.5", "en-US", Some(1234.5)),
            ("1 234,5", "ru-RU", Some(1234.5)),
            ("1.234,5", "de-DE", Some(1234.5)),
            ("(12)", "en-US", Some(-12.0)),
            ("12,5%", "ru-RU", Some(0.125)),
            ("$1,000", "en-US", Some(1000.0)),
            ("1e3", "en-US", Some(1000.0)),
            ("12a", "en-US", None),
            ("1.5", "ru-RU", None),
            ("", "en-US", None),
        ] {
            assert_eq!(parse(text, culture(tag)), value, "{text} {tag}");
        }
    }

    #[test]
    fn patterns_follow_dotnet() {
        for (number, pattern, tag, text) in [
            (1234.5, "N2", "en-US", "1,234.50"),
            (1234.5, "#,##0.00", "en-US", "1,234.50"),
            (0.256, "P1", "en-US", "25.6%"),
            (7.0, "000", "en-US", "007"),
            (7.0, "D3", "en-US", "007"),
            (255.0, "X", "en-US", "FF"),
            (-1.5, "0.0;(0.0)", "en-US", "(1.5)"),
            (1.0, "0.##", "en-US", "1"),
            (1.25, "0.0#", "ru-RU", "1,25"),
            (0.5, "0%", "en-US", "50%"),
            (12_345_678.0, "000-00-000", "en-US", "123-45-678"),
            (1.005, "F2", "en-US", "1.01"),
        ] {
            assert_eq!(
                format(number, pattern, culture(tag)).as_deref(),
                Some(text),
                "{number} {pattern}"
            );
        }
        assert_eq!(number_text(1e20), "1E+20");
        assert_eq!(number_text(0.1), "0.1");
    }
}
