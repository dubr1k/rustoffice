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
    let has_exponent = tokens
        .iter()
        .any(|token| matches!(token, Token::Exponent(..)));
    // В экспоненциальной записи знак процента число не меняет.
    let value = if has_exponent {
        value
    } else {
        value * 100f64.powi(percents as i32)
    };
    if let Some(slash) = tokens.iter().position(|token| *token == Token::Slash) {
        return fraction(tokens, slash, value, language, group_mark);
    }
    if let Some(at) = tokens
        .iter()
        .position(|token| matches!(token, Token::Exponent(..)))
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
    // Пустое место `?` занимает и разделитель справа от него.
    let push_space = |output: &mut String, right: usize| {
        output.push('\u{2007}');
        if grouped && right > 0 && right.is_multiple_of(3) {
            output.push('\u{2007}');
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
                    '?' => push_space(&mut output, right),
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
    // Запятая в конце мантиссы здесь не делит на тысячу.
    let end = mantissa
        .iter()
        .rposition(|token| *token != Token::Group)
        .map_or(0, |index| index + 1);
    let mantissa = &mantissa[..end];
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
    // Ноль заполняет все места целой части, даже `#`.
    let mut shown = mantissa.to_vec();
    if value == 0.0 {
        for token in &mut shown[..point] {
            if let Token::Digit(kind) = token {
                *kind = '0';
            }
        }
    }
    let mut output = decimal(&shown, reduced, language, group_mark);
    let Token::Exponent(mark, plus) = rest[0] else {
        return output;
    };
    output.push(mark);
    // Литералы внутри степени остаются на своих местах, а знак стоит перед
    // первой цифрой.
    let tail = &rest[1..];
    let slots = digits(tail);
    let shown: Vec<char> = exponent.unsigned_abs().to_string().chars().collect();
    let sign = match exponent {
        ..0 => "-",
        _ if plus => "+",
        _ => "",
    };
    let mut slot = 0;
    for token in tail {
        let Token::Digit(kind) = token else {
            output.push_str(&literal(token, language));
            continue;
        };
        if slot == 0 {
            output.push_str(sign);
            if shown.len() > slots {
                output.extend(&shown[..shown.len() - slots]);
            }
        }
        let right = slots - slot - 1;
        slot += 1;
        if right < shown.len() {
            output.push(shown[shown.len() - right - 1]);
        } else {
            match kind {
                '0' => output.push('0'),
                '?' => output.push(' '),
                _ => {}
            }
        }
    }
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

/// Цифры по знакам `0`, `#`, `?` без разделителей. Знаки правее `0` сами
/// становятся нулями.
fn slots(kinds: &[char], shown: &str) -> String {
    let digits: Vec<char> = shown.chars().collect();
    let extra = digits.len().saturating_sub(kinds.len());
    let mut output: String = digits[..extra].iter().collect();
    let mut is_zero = false;
    for (at, kind) in kinds.iter().enumerate() {
        let right = kinds.len() - at - 1;
        is_zero |= *kind == '0';
        if right < digits.len() {
            output.push(digits[digits.len() - right - 1]);
        } else if is_zero {
            output.push('0');
        } else if *kind == '?' {
            output.push(' ');
        }
    }
    output
}

/// Части дробного формата: целая часть, разделитель, числитель, литералы до и
/// после черты, знаменатель и остаток.
struct Parts<'t> {
    whole: &'t [Token],
    gap: &'t [Token],
    top: Vec<char>,
    before: &'t [Token],
    after: &'t [Token],
    bottom: Vec<char>,
    tail: &'t [Token],
}

impl<'t> Parts<'t> {
    fn new(tokens: &'t [Token], slash: usize) -> Self {
        let is_digit = |token: &Token| matches!(token, Token::Digit(_));
        let kinds = |tokens: &[Token]| {
            let kinds = tokens.iter().filter_map(|token| match token {
                Token::Digit(kind) => Some(*kind),
                _ => None,
            });
            kinds.collect()
        };
        let (left, right) = (&tokens[..slash], &tokens[slash + 1..]);
        // Числитель — ближайшая к черте группа цифр, между ними могут стоять
        // литералы.
        let end = left.iter().rposition(is_digit).map_or(0, |at| at + 1);
        let start = left[..end]
            .iter()
            .rposition(|token| !is_digit(token))
            .map_or(0, |at| at + 1);
        let last = left[..start]
            .iter()
            .rposition(is_digit)
            .map_or(0, |at| at + 1);
        let first = right.iter().position(is_digit).unwrap_or(0);
        let count = right[first..]
            .iter()
            .take_while(|own| is_digit(own))
            .count();
        Self {
            whole: &left[..last],
            gap: &left[last..start],
            top: kinds(&left[start..end]),
            before: &left[end..],
            after: &right[..first],
            bottom: kinds(&right[first..first + count]),
            tail: &right[first + count..],
        }
    }
}

fn fraction(
    tokens: &[Token],
    slash: usize,
    value: f64,
    language: Language,
    group_mark: char,
) -> String {
    let parts = Parts::new(tokens, slash);
    let text = |tokens: &[Token]| -> String {
        tokens
            .iter()
            .map(|token| literal(token, language))
            .collect()
    };
    let has_whole = !parts.whole.is_empty();
    let size = value.abs();
    let mut whole = if has_whole { size.floor() } else { 0.0 };
    // Знаменатель может быть задан числом: `# ?/8`.
    let fixed = match tokens.get(slash + 1) {
        Some(Token::Literal(own)) => {
            let digits: String = own.chars().take_while(char::is_ascii_digit).collect();
            digits.parse::<u64>().ok().filter(|own| *own > 0)
        }
        _ => None,
    };
    let (mut top, bottom) = match fixed {
        Some(bottom) => (((size - whole) * bottom as f64).round() as u64, bottom),
        None => {
            let limit = 10u64.pow(parts.bottom.len().clamp(1, 4) as u32) - 1;
            approximate(size - whole, limit)
        }
    };
    if has_whole && top == bottom {
        whole += 1.0;
        top = 0;
    }
    let has = |kind: char| move |token: &Token| matches!(token, Token::Digit(own) if *own == kind);
    let (whole_zero, whole_space) = (
        parts.whole.iter().any(has('0')),
        parts.whole.iter().any(has('?')),
    );
    let top_zero = parts.top.contains(&'0');
    let mut output = String::new();
    if has_whole {
        let is_blank = top == 0 && !top_zero;
        let is_hidden = whole == 0.0 && !whole_zero && (top != 0 || top_zero && !whole_space);
        if is_hidden {
            // Нулевая целая часть не видна. Разделитель уходит вместе с ней,
            // если `?` не требует сохранить ширину.
            let shown = decimal(parts.whole, 0.0, language, group_mark);
            output.push_str(&shown);
            let gap = text(parts.gap).chars().count();
            if whole_space || parts.top.contains(&'?') {
                output.push_str(&" ".repeat(gap));
            }
        } else {
            let mut own = parts.whole.to_vec();
            // Ноль без дробной части виден, даже если у целой только знаки `#`.
            if whole == 0.0
                && let Some(last) = own.last_mut()
            {
                *last = Token::Digit('0');
            }
            output = decimal(&own, whole, language, group_mark);
            if is_blank {
                // Дробной части нет. Место под неё остаётся, если в формате
                // есть `?`.
                let keeps = whole_space || parts.top.contains(&'?') || parts.bottom.contains(&'?');
                if keeps || fixed.is_some() {
                    let width = text(parts.gap).chars().count()
                        + parts.top.len()
                        + text(parts.before).chars().count()
                        + 1
                        + text(parts.after).chars().count()
                        + parts.bottom.len();
                    output.push_str(&" ".repeat(width));
                }
                let rest = match (fixed, tokens.get(slash + 1)) {
                    (Some(_), Some(Token::Literal(own))) => {
                        let own = own.trim_start_matches(|c: char| c.is_ascii_digit());
                        format!("{own}{}", text(&tokens[slash + 2..]))
                    }
                    _ => text(parts.tail),
                };
                output.push_str(&rest);
                return if value < 0.0 {
                    format!("-{output}")
                } else {
                    output
                };
            }
            output.push_str(&text(parts.gap));
        }
    } else {
        output.push_str(&text(parts.gap));
    }
    output.push_str(&slots(&parts.top, &top.to_string()));
    output.push_str(&text(parts.before));
    output.push('/');
    if fixed.is_some() {
        // Число знаменателя стоит в самом литерале.
        output.push_str(&text(&tokens[slash + 1..]));
    } else {
        output.push_str(&text(parts.after));
        let shown = bottom.to_string();
        let width = parts.bottom.len();
        if parts.bottom.contains(&'0') {
            output.push_str(&format!("{shown:0>width$}"));
        } else {
            let spaces = parts.bottom.iter().filter(|own| **own == '?').count();
            output.push_str(&format!("{shown:<spaces$}"));
        }
        output.push_str(&text(parts.tail));
    }
    if value < 0.0 {
        format!("-{output}")
    } else {
        output
    }
}
