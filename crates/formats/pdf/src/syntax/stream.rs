//! Операторы потока содержимого и их места. Байты между ними не разбираются,
//! поэтому нетронутая часть страницы остаётся прежней.

use std::ops::Range;

use super::lexer::{skip_space, string_end, token_end, value_end};

/// Оператор вместе с операндами.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Operator {
    pub start: usize,
    /// Начало имени: перед ним стоят операнды.
    pub name: usize,
    /// Конец имени, а у встроенного изображения — конец `EI`.
    pub end: usize,
}

/// Все операторы стандарта. По ним видно, что после данных встроенного
/// изображения снова идёт содержимое страницы.
const KNOWN: [&[u8]; 73] = [
    b"b", b"B", b"b*", b"B*", b"BDC", b"BI", b"BMC", b"BT", b"BX", b"c", b"cm", b"CS", b"cs", b"d",
    b"d0", b"d1", b"Do", b"DP", b"EI", b"EMC", b"ET", b"EX", b"f", b"F", b"f*", b"G", b"g", b"gs",
    b"h", b"i", b"ID", b"j", b"J", b"K", b"k", b"l", b"m", b"M", b"MP", b"n", b"q", b"Q", b"re",
    b"RG", b"rg", b"ri", b"s", b"S", b"SC", b"sc", b"SCN", b"scn", b"sh", b"T*", b"Tc", b"Td",
    b"TD", b"Tf", b"Tj", b"TJ", b"TL", b"Tm", b"Tr", b"Ts", b"Tw", b"Tz", b"v", b"w", b"W", b"W*",
    b"y", b"'", b"\"",
];

impl Operator {
    pub fn range(&self) -> Range<usize> {
        self.start..self.end
    }

    pub fn name<'d>(&self, data: &'d [u8]) -> &'d [u8] {
        let end = token_end(data, self.name).min(self.end);
        &data[self.name..end]
    }

    /// Значения перед именем по порядку.
    pub fn operands<'d>(&self, data: &'d [u8]) -> Vec<&'d [u8]> {
        let part = &data[self.start..self.name];
        let mut output = Vec::new();
        let mut at = skip_space(part, 0);
        while let Some(end) = operand_end(part, at).filter(|end| *end > at) {
            output.push(&part[at..end]);
            at = skip_space(part, end);
        }
        output
    }

    /// Числа среди операндов.
    pub fn numbers(&self, data: &[u8]) -> Vec<f64> {
        let operands = self.operands(data);
        operands.into_iter().filter_map(number).collect()
    }
}

/// Число PDF. Программы пишут и `.5`, и `5.`.
pub(crate) fn number(token: &[u8]) -> Option<f64> {
    let value: f64 = std::str::from_utf8(token).ok()?.parse().ok()?;
    value.is_finite().then_some(value)
}

/// Имя без косой черты и с раскрытыми кодами `#20`.
pub(crate) fn plain_name(token: &[u8]) -> Vec<u8> {
    let token = token.strip_prefix(b"/").unwrap_or(token);
    let digit = |byte: Option<&u8>| char::from(*byte?).to_digit(16);
    let mut output = Vec::with_capacity(token.len());
    let mut at = 0;
    while let Some(byte) = token.get(at) {
        let code = digit(token.get(at + 1)).zip(digit(token.get(at + 2)));
        match (byte, code) {
            (b'#', Some((high, low))) => {
                output.push((high * 16 + low) as u8);
                at += 3;
            }
            _ => {
                output.push(*byte);
                at += 1;
            }
        }
    }
    output
}

/// Байты строки в круглых или угловых скобках.
pub(crate) fn string_bytes(token: &[u8]) -> Vec<u8> {
    match token.first() {
        Some(b'(') => literal(&token[1..token.len().saturating_sub(1).max(1)]),
        Some(b'<') => {
            let digits = token
                .iter()
                .filter_map(|byte| char::from(*byte).to_digit(16));
            let digits: Vec<u32> = digits.collect();
            let pairs = digits.chunks(2);
            // Недостающая последняя цифра по стандарту равна нулю.
            pairs
                .map(|pair| (pair[0] * 16 + pair.get(1).unwrap_or(&0)) as u8)
                .collect()
        }
        _ => Vec::new(),
    }
}

fn literal(body: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(body.len());
    let mut at = 0;
    while let Some(byte) = body.get(at) {
        at += 1;
        if *byte == b'\r' {
            // Перевод строки любого вида читается как один байт.
            at += usize::from(body.get(at) == Some(&b'\n'));
            output.push(b'\n');
            continue;
        }
        if *byte != b'\\' {
            output.push(*byte);
            continue;
        }
        let Some(next) = body.get(at) else { break };
        at += 1;
        match next {
            b'n' => output.push(b'\n'),
            b'r' => output.push(b'\r'),
            b't' => output.push(b'\t'),
            b'b' => output.push(8),
            b'f' => output.push(12),
            b'\n' => {}
            b'\r' => at += usize::from(body.get(at) == Some(&b'\n')),
            b'0'..=b'7' => {
                let mut code = u32::from(next - b'0');
                for _ in 0..2 {
                    let Some(digit @ b'0'..=b'7') = body.get(at) else {
                        break;
                    };
                    code = code * 8 + u32::from(digit - b'0');
                    at += 1;
                }
                output.push(code as u8);
            }
            other => output.push(*other),
        }
    }
    output
}

fn number_end(data: &[u8], mut at: usize) -> usize {
    while matches!(data.get(at), Some(b'0'..=b'9' | b'.' | b'+' | b'-')) {
        at += 1;
    }
    at
}

/// Конец операнда. Число может стоять вплотную к имени оператора.
fn operand_end(data: &[u8], at: usize) -> Option<usize> {
    match data.get(at)? {
        b'0'..=b'9' | b'.' | b'+' | b'-' => Some(number_end(data, at)),
        b'(' => string_end(data, at),
        b'/' | b'[' | b'<' => value_end(data, at),
        _ => {
            let end = token_end(data, at);
            matches!(&data[at..end], b"true" | b"false" | b"null").then_some(end)
        }
    }
}

/// Операторы по порядку. Разбор останавливается там, где поток оборван.
pub(crate) fn operators(data: &[u8]) -> Vec<Operator> {
    let mut output = Vec::new();
    let mut at = skip_space(data, 0);
    let mut start = at;
    while at < data.len() {
        if let Some(end) = operand_end(data, at) {
            at = skip_space(data, end);
            continue;
        }
        let end = token_end(data, at);
        if end == at {
            if matches!(data[at], b'(' | b'[' | b'<' | b'/') {
                break;
            }
            // Лишняя закрывающая скобка.
            at = skip_space(data, at + 1);
            start = at;
            continue;
        }
        let mut operator = Operator {
            start,
            name: at,
            end,
        };
        if &data[at..end] == b"BI" {
            let Some(end) = image_end(data, end) else {
                break;
            };
            operator.end = end;
        }
        output.push(operator);
        at = skip_space(data, operator.end);
        start = at;
    }
    output
}

/// Конец встроенного изображения вместе с `EI`.
fn image_end(data: &[u8], mut at: usize) -> Option<usize> {
    loop {
        at = skip_space(data, at);
        if data.get(at)? != &b'/' {
            break;
        }
        let value = skip_space(data, token_end(data, at + 1));
        at = value_end(data, value)?;
    }
    if !data.get(at..)?.starts_with(b"ID") {
        return None;
    }
    let is_space = |byte: Option<&u8>| byte.is_none_or(|byte| byte.is_ascii_whitespace());
    let mut from = at + 3;
    loop {
        let found = data
            .get(from..)?
            .windows(2)
            .position(|pair| pair == b"EI")?;
        let (begin, end) = (from + found, from + found + 2);
        let is_apart = is_space(data.get(begin.wrapping_sub(1))) && is_space(data.get(end));
        if is_apart && is_content(&data[end..]) {
            return Some(end);
        }
        from = begin + 1;
    }
}

/// Начинаются ли байты с операторов страницы, а не с точек изображения.
fn is_content(data: &[u8]) -> bool {
    const CHECKED: usize = 3;
    let mut at = skip_space(data, 0);
    let mut count = 0;
    while at < data.len() && count < CHECKED {
        if let Some(end) = operand_end(data, at) {
            at = skip_space(data, end);
            continue;
        }
        let end = token_end(data, at);
        if !KNOWN.contains(&&data[at..end]) {
            return false;
        }
        count += 1;
        at = skip_space(data, end);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(data: &[u8]) -> Vec<&[u8]> {
        let all = operators(data);
        all.iter().map(|one| one.name(data)).collect()
    }

    #[test]
    fn operators_keep_their_places() {
        let data = b"q 1 0 0 1 5 6cm BT /F#201 12 Tf [(a\\)b)-20<41>]TJ (x)' ET Q % end\n0 g";
        let expected: [&[u8]; 9] = [b"q", b"cm", b"BT", b"Tf", b"TJ", b"'", b"ET", b"Q", b"g"];
        assert_eq!(names(data), expected);
        let all = operators(data);
        assert_eq!(all[1].numbers(data), [1.0, 0.0, 0.0, 1.0, 5.0, 6.0]);
        assert_eq!(all[3].operands(data), [&b"/F#201"[..], b"12"]);
        assert_eq!(plain_name(b"/F#201"), b"F 1");
        assert_eq!(&data[all[4].range()], &b"[(a\\)b)-20<41>]TJ"[..]);
    }

    #[test]
    fn image_data_is_not_content() {
        let data = b"BI /W 2 /H 1 /BPC 8 /CS /G ID a EI \xFFz EI Q 1 g";
        assert_eq!(names(data), [&b"BI"[..], b"Q", b"g"]);
    }

    #[test]
    fn strings_are_decoded() {
        assert_eq!(string_bytes(b"(a\\(\\101\\\n\\7z)"), b"a(A\x07z");
        assert_eq!(string_bytes(b"<4 142 5>"), b"ABP");
        assert_eq!(string_bytes(b"("), b"");
    }
}
