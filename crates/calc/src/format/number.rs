use ro_i18n::Language;

use super::parse::{Section, Token};
use crate::numeric;
use crate::syntax::FormulaLocale;

/// Общий формат: до 11 знаков, для очень больших и малых чисел экспонента.
pub(super) fn general(value: f64, language: Language) -> String {
    let localized = |text: String| text.replace('.', &language.decimal().to_string());
    if value == 0.0 {
        return "0".into();
    }
    let size = value.abs();
    let sign = if value < 0.0 { "-" } else { "" };
    let exponent = format!("{size:.5e}")
        .split_once('e')
        .and_then(|(_, exponent)| exponent.parse::<i32>().ok())
        .unwrap_or(0);
    let digits = |places: usize| {
        let text = format!("{size:.places$}");
        if text.contains('.') {
            text.trim_end_matches('0').trim_end_matches('.').to_owned()
        } else {
            text
        }
    };
    if (0..11).contains(&exponent) {
        let places = (9 - exponent).max(0) as usize;
        return localized(format!("{sign}{}", digits(places)));
    }
    if exponent < 0 {
        let full = digits(20);
        let exact = numeric::round15(size);
        let short = digits(9);
        let lossless = short.parse::<f64>().is_ok_and(|shown| shown == exact);
        if exponent >= -4 || (lossless && full.len() <= 11) {
            return localized(format!("{sign}{short}"));
        }
    }
    let scientific = format!("{size:.5e}");
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let mantissa = mantissa.trim_end_matches('0').trim_end_matches('.');
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let mark = if exponent < 0 { '-' } else { '+' };
    localized(format!("{sign}{mantissa}E{mark}{:02}", exponent.abs()))
}

pub(super) fn render(
    section: &Section,
    value: f64,
    language: Language,
    group_mark: char,
) -> String {
    let tokens = &section.tokens;
    if tokens.iter().any(|token| matches!(token, Token::General)) {
        return tokens
            .iter()
            .map(|token| match token {
                Token::General => general(value, language),
                other => literal(other, language),
            })
            .collect();
    }
    let has_digits = tokens.iter().any(|token| matches!(token, Token::Digit(_)));
    if !has_digits {
        let body: String = tokens
            .iter()
            .map(|token| literal(token, language))
            .collect();
        return if value < 0.0 {
            format!("-{body}")
        } else {
            body
        };
    }
    let percents = tokens
        .iter()
        .filter(|token| matches!(token, Token::Percent))
        .count();
    let value = value * 100f64.powi(percents as i32);
    if let Some(slash) = tokens.iter().position(|token| *token == Token::Slash) {
        return fraction(tokens, slash, value, language, group_mark);
    }
    if let Some(at) = tokens
        .iter()
        .position(|token| matches!(token, Token::Exponent(_)))
    {
        return scientific(tokens, at, value, language, group_mark);
    }
    decimal(tokens, value, language, group_mark)
}

fn literal(token: &Token, language: Language) -> String {
    match token {
        Token::Literal(text) => text.clone(),
        Token::Skip(_) => " ".into(),
        Token::Percent => "%".into(),
        Token::Point => language.decimal().to_string(),
        Token::Slash => "/".into(),
        _ => String::new(),
    }
}

/// Раскладывает число по знакам `0`, `#`, `?` с литералами между ними.
fn decimal(tokens: &[Token], value: f64, language: Language, group_mark: char) -> String {
    let point = tokens
        .iter()
        .position(|token| *token == Token::Point)
        .unwrap_or(tokens.len());
    let last_digit = tokens
        .iter()
        .rposition(|token| matches!(token, Token::Digit(_)))
        .unwrap_or(0);
    // Запятые сразу после последней цифры целой части делят на тысячу.
    let last_whole = tokens[..point]
        .iter()
        .rposition(|token| matches!(token, Token::Digit(_)));
    let is_scale = |index: usize| {
        tokens[index] == Token::Group
            && (index > last_digit || last_whole.is_none_or(|last| index > last && index < point))
    };
    let scale = (0..tokens.len()).filter(|index| is_scale(*index)).count();
    let grouped = (0..point).any(|index| tokens[index] == Token::Group && !is_scale(index));
    let places = tokens[point.min(tokens.len())..]
        .iter()
        .filter(|token| matches!(token, Token::Digit(_)))
        .count();
    let scaled = numeric::round(value / 1000f64.powi(scale as i32), places as i32);
    let text = format!("{:.places$}", scaled.abs());
    let (whole, part) = text.split_once('.').unwrap_or((&text, ""));
    let whole = if whole == "0" { "" } else { whole };
    let mut output = String::new();
    let whole_slots = tokens[..point]
        .iter()
        .filter(|token| matches!(token, Token::Digit(_)))
        .count();
    let digits: Vec<char> = whole.chars().collect();
    // Печатает цифру с разделителем разрядов, если справа осталось кратное трём.
    let push = |output: &mut String, symbol: char, right: usize| {
        output.push(symbol);
        if grouped && right > 0 && right.is_multiple_of(3) {
            output.push(group_mark);
        }
    };
    let mut slot = 0;
    for token in &tokens[..point] {
        if let Token::Digit(kind) = token {
            let right = whole_slots - slot - 1;
            if slot == 0 && digits.len() > whole_slots {
                for (index, digit) in digits[..digits.len() - whole_slots].iter().enumerate() {
                    push(&mut output, *digit, digits.len() - index - 1);
                }
            }
            if right < digits.len() {
                push(&mut output, digits[digits.len() - right - 1], right);
            } else {
                match kind {
                    '0' => push(&mut output, '0', right),
                    '?' => output.push('\u{2007}'),
                    _ => {}
                }
            }
            slot += 1;
        } else {
            output.push_str(&literal(token, language));
        }
    }
    if whole_slots == 0 && !digits.is_empty() {
        output.push_str(whole);
    }
    let significant = part.trim_end_matches('0').len();
    for (place, token) in tokens[point..].iter().scan(0usize, |place, token| {
        let current = *place;
        *place += usize::from(matches!(token, Token::Digit(_)));
        Some((current, token))
    }) {
        match token {
            Token::Digit(kind) => {
                let digit = part[place..].chars().next().unwrap_or('0');
                if place < significant || *kind == '0' {
                    output.push(digit);
                } else if *kind == '?' {
                    output.push('\u{2007}');
                }
            }
            other => output.push_str(&literal(other, language)),
        }
    }
    let output = output.replace('\u{2007}', " ");
    // Знак ставится перед всем текстом. Округлённый до нуля минус исчезает.
    if value < 0.0 && scaled != 0.0 {
        format!("-{output}")
    } else {
        output
    }
}

fn scientific(
    tokens: &[Token],
    at: usize,
    value: f64,
    language: Language,
    group_mark: char,
) -> String {
    let (mantissa, rest) = tokens.split_at(at);
    let point = mantissa
        .iter()
        .position(|token| *token == Token::Point)
        .unwrap_or(mantissa.len());
    let digits = |tokens: &[Token]| {
        tokens
            .iter()
            .filter(|token| matches!(token, Token::Digit(_)))
            .count()
    };
    let whole = digits(&mantissa[..point]).max(1) as i32;
    let places = digits(&mantissa[point..]);
    let mut exponent = 0;
    if value != 0.0 {
        let natural = format!("{:e}", value.abs())
            .split_once('e')
            .and_then(|(_, text)| text.parse::<i32>().ok())
            .unwrap_or(0);
        exponent = natural.div_euclid(whole) * whole;
        let shown = numeric::round(value.abs() / 10f64.powi(exponent), places as i32);
        if shown >= 10f64.powi(whole) {
            exponent += whole;
        }
    }
    let power = 10f64.powi(exponent.abs());
    let reduced = if exponent >= 0 {
        value / power
    } else {
        value * power
    };
    let mut output = decimal(mantissa, reduced, language, group_mark);
    let Token::Exponent(plus) = rest[0] else {
        return output;
    };
    let width = digits(rest);
    output.push('E');
    if exponent < 0 {
        output.push('-');
    } else if plus {
        output.push('+');
    }
    output.push_str(&format!("{:0width$}", exponent.abs()));
    let tail = rest
        .iter()
        .rposition(|token| matches!(token, Token::Digit(_)))
        .unwrap_or(0);
    output.extend(
        rest[tail + 1..]
            .iter()
            .map(|token| literal(token, language)),
    );
    output
}

/// Лучшее приближение `numerator/denominator` со знаменателем не больше предела.
fn approximate(value: f64, limit: u64) -> (u64, u64) {
    let mut best = (value.round() as u64, 1);
    let mut error = (value - value.round()).abs();
    for denominator in 2..=limit {
        let numerator = (value * denominator as f64).round();
        let distance = (value - numerator / denominator as f64).abs();
        if distance < error - 1e-12 {
            best = (numerator as u64, denominator);
            error = distance;
        }
    }
    best
}

fn fraction(
    tokens: &[Token],
    slash: usize,
    value: f64,
    language: Language,
    group_mark: char,
) -> String {
    // Числитель — группа цифр прямо перед чертой, целая часть — всё до неё.
    let start = tokens[..slash]
        .iter()
        .rposition(|token| !matches!(token, Token::Digit(_)))
        .map_or(0, |index| index + 1);
    let after = &tokens[slash + 1..];
    let end = after
        .iter()
        .position(|token| !matches!(token, Token::Digit(_)))
        .unwrap_or(after.len());
    let top_width = slash - start;
    let has_whole = tokens[..start]
        .iter()
        .any(|token| matches!(token, Token::Digit(_)));
    let size = value.abs();
    let whole = if has_whole { size.floor() } else { 0.0 };
    let fixed: Option<u64> = match after.first() {
        Some(Token::Literal(text)) => text
            .chars()
            .take_while(char::is_ascii_digit)
            .collect::<String>()
            .parse()
            .ok(),
        _ => None,
    };
    let (mut whole, mut top, bottom) = match fixed {
        Some(bottom) if bottom > 0 => (
            whole,
            ((size - whole) * bottom as f64).round() as u64,
            bottom,
        ),
        _ => {
            let limit = 10u64.pow(end.clamp(1, 4) as u32) - 1;
            let (top, bottom) = approximate(size - whole, limit);
            (whole, top, bottom)
        }
    };
    if has_whole && top == bottom {
        whole += 1.0;
        top = 0;
    }
    let mut output = String::new();
    if has_whole {
        let hide_zero = whole == 0.0 && top != 0;
        let mut own = tokens[..start].to_vec();
        // Ноль без дробной части виден, даже если у целой только знаки `#`.
        if whole == 0.0
            && top == 0
            && let Some(last) = own.iter_mut().rfind(|own| matches!(own, Token::Digit(_)))
        {
            *last = Token::Digit('0');
        }
        output = decimal(&own, whole, language, group_mark);
        if hide_zero {
            output = output.replace('0', "");
        }
    } else {
        output.extend(tokens[..start].iter().map(|token| literal(token, language)));
    }
    let bottom_width = if fixed.is_some() { 0 } else { end };
    if top == 0 && has_whole {
        // Дробной части нет: место под неё остаётся пустым.
        output.push_str(&" ".repeat(top_width + 1 + bottom_width));
    } else {
        output.push_str(&format!("{top:>top_width$}/{bottom:<bottom_width$}"));
    }
    let tail = match after.first() {
        Some(Token::Literal(text)) if fixed.is_some() => {
            output.push_str(text.trim_start_matches(|c: char| c.is_ascii_digit()));
            1
        }
        _ => end,
    };
    output.extend(after[tail..].iter().map(|token| literal(token, language)));
    if value < 0.0 {
        format!("-{output}")
    } else {
        output
    }
}
