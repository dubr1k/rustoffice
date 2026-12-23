//! Замена ссылок на объекты внутри значения. Всё остальное копируется.

use super::lexer::{elements, reference_end, skip_space, string_end, token_end, value_end};

/// Номер и поколение объекта.
pub(crate) type ObjectId = (u32, i32);

/// Переписывает значение, подставляя вместо каждой ссылки ответ `link`. Без
/// ответа ссылка исчезает: из списка объектов удаляется, в другом месте
/// становится пустым значением.
pub(crate) fn relink(
    data: &[u8],
    link: &mut dyn FnMut(ObjectId) -> Option<String>,
) -> Option<Vec<u8>> {
    let mut output = Vec::with_capacity(data.len() + 16);
    let mut at = 0;
    while let Some(byte) = data.get(at) {
        let end = match byte {
            b'%' => {
                at = skip_space(data, at);
                output.push(b'\n');
                continue;
            }
            b'(' => string_end(data, at)?,
            b'<' if data.get(at + 1) == Some(&b'<') => at + 2,
            b'<' => at + data[at..].iter().position(|byte| *byte == b'>')? + 1,
            b'/' => token_end(data, at + 1),
            b'[' => {
                let end = value_end(data, at)?;
                if let Some(list) = references(&data[at..end]) {
                    let known: Vec<String> = list.into_iter().filter_map(&mut *link).collect();
                    output.push(b'[');
                    output.extend_from_slice(known.join(" ").as_bytes());
                    output.push(b']');
                    at = end;
                    continue;
                }
                at + 1
            }
            b'0'..=b'9' => match reference_end(data, at) {
                Some(end) => {
                    let known = reference(&data[at..end]).and_then(&mut *link);
                    output.extend_from_slice(known.as_deref().unwrap_or("null").as_bytes());
                    at = end;
                    continue;
                }
                None => token_end(data, at),
            },
            _ => token_end(data, at).max(at + 1),
        };
        output.extend_from_slice(&data[at..end]);
        at = end;
    }
    Some(output)
}

/// Ссылка вида `12 0 R`.
pub(crate) fn reference(data: &[u8]) -> Option<ObjectId> {
    (reference_end(data, 0) == Some(data.len())).then_some(())?;
    let text = std::str::from_utf8(data).ok()?;
    let mut parts = text.split_ascii_whitespace();
    Some((parts.next()?.parse().ok()?, parts.next()?.parse().ok()?))
}

/// Массив, в котором нет ничего, кроме ссылок.
fn references(data: &[u8]) -> Option<Vec<ObjectId>> {
    reference_end(data, skip_space(data, 1))?;
    let list = elements(data)?;
    list.iter().map(|value| reference(value)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn references_are_replaced_and_dropped() {
        let mut link =
            |(number, _): ObjectId| (number != 7).then(|| format!("{} 0 R", number + 10));
        let mut run = |text: &str| {
            let data = relink(text.as_bytes(), &mut link).unwrap();
            String::from_utf8(data).unwrap()
        };
        assert_eq!(
            run("<</A 1 0 R/B(1 0 R)/C 12>>"),
            "<</A 11 0 R/B(1 0 R)/C 12>>"
        );
        assert_eq!(run("[1 0 R 7 0 R 2 0 R]"), "[11 0 R 12 0 R]");
        assert_eq!(run("[7 0 R/XYZ 0 1 0]"), "[null/XYZ 0 1 0]");
        assert_eq!(run("<0102>[/X<</P 7 0 R>>]"), "<0102>[/X<</P null>>]");
    }
}
