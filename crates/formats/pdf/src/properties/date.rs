//! Дата PDF вида `D:20261222101500+03'00'`.

/// Та же дата в записи ISO 8601. Незнакомая запись остаётся как есть.
pub fn iso(text: &str) -> String {
    convert(text).unwrap_or_else(|| text.to_owned())
}

fn convert(text: &str) -> Option<String> {
    let text = text.strip_prefix("D:").unwrap_or(text);
    let length = text.bytes().take_while(u8::is_ascii_digit).count();
    let (digits, zone) = text.split_at(length);
    let pair = |at: usize| digits.get(at..at + 2);
    let mut output = digits.get(..4)?.to_owned();
    for at in [4, 6] {
        match pair(at) {
            Some(part) => output += &format!("-{part}"),
            None => return Some(output),
        }
    }
    let Some(hour) = pair(8) else {
        return Some(output);
    };
    let (minute, second) = (pair(10).unwrap_or("00"), pair(12).unwrap_or("00"));
    output += &format!("T{hour}:{minute}:{second}");
    let sign = zone.chars().next();
    let shift: String = zone.chars().filter(char::is_ascii_digit).collect();
    match (sign, shift.get(..2)) {
        (Some(sign @ ('+' | '-')), Some(hours)) => {
            let minutes = shift.get(2..4).unwrap_or("00");
            output += &format!("{sign}{hours}:{minutes}");
        }
        (Some('Z'), _) => output.push('Z'),
        _ => {}
    }
    Some(output)
}

#[cfg(test)]
mod tests {
    use super::iso;

    #[test]
    fn dates_are_shown_in_iso() {
        assert_eq!(iso("D:20261222101500+03'00'"), "2026-12-22T10:15:00+03:00");
        assert_eq!(iso("D:202612221015Z"), "2026-12-22T10:15:00Z");
        assert_eq!(iso("D:2026"), "2026");
        assert_eq!(iso("вчера"), "вчера");
    }
}
