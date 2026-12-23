//! Ячейки таблицы: полосы строк, где каждая ячейка — короткая двоичная запись.

use ro_codecs::bytes::Bytes;

use crate::file::Message;

/// Значение ячейки.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Content {
    #[default]
    Blank,
    Number(f64),
    /// Номер строки в общем списке.
    Text(u32),
    /// Секунды от начала 2001 года.
    Moment(f64),
    Bool(bool),
    /// Длительность в секундах.
    Span(f64),
    Error,
    /// Номер оформленного текста.
    Rich(u32),
}

/// Запись ячейки: значение и номера в списках таблицы.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Entry {
    pub content: Content,
    pub cell_style: Option<u32>,
    pub text_style: Option<u32>,
    pub formula: Option<u32>,
    pub format: Option<u32>,
    pub comment: Option<u32>,
    /// Ячейка с ползунком, меню или флажком.
    pub has_control: bool,
    pub has_rule: bool,
    /// Номер формата относится к списку старых версий.
    pub is_old: bool,
}

/// Ячейки одной строки: столбец и запись.
pub fn row(own: Message) -> Vec<(u32, Entry)> {
    let fresh = own.bytes(6).zip(own.bytes(7));
    let is_old = fresh.is_none_or(|(data, _)| data.is_empty());
    let found = match is_old {
        true => own.bytes(3).zip(own.bytes(4)),
        false => fresh,
    };
    let Some((data, offsets)) = found else {
        return Vec::new();
    };
    let scale = match !is_old && own.flag(8).unwrap_or(false) {
        true => 4,
        false => 1,
    };
    let (offsets, _) = offsets.as_chunks::<2>();
    let starts: Vec<(u32, usize)> = (0..)
        .zip(offsets)
        .filter_map(|(column, own)| {
            let own = usize::try_from(i16::from_le_bytes(*own)).ok()?;
            Some((column, own * scale))
        })
        .collect();
    let mut output = Vec::with_capacity(starts.len());
    for (index, (column, start)) in starts.iter().enumerate() {
        let end = starts.get(index + 1).map_or(data.len(), |own| own.1);
        let Some(own) = data.get(*start..end.min(data.len())) else {
            continue;
        };
        let entry = match is_old {
            true => old(own),
            false => cell(own),
        };
        output.extend(entry.map(|entry| (*column, entry)));
    }
    output
}

fn content(kind: u8, number: Option<f64>, text: Option<u32>, rich: Option<u32>) -> Content {
    let number_or = |make: fn(f64) -> Content| number.map_or(Content::Blank, make);
    match kind {
        2 | 10 => number_or(Content::Number),
        3 => text.map_or(Content::Blank, Content::Text),
        5 => number_or(Content::Moment),
        6 => Content::Bool(number.unwrap_or(0.0) != 0.0),
        7 => number_or(Content::Span),
        8 => Content::Error,
        9 => match (rich, text) {
            (Some(rich), _) => Content::Rich(rich),
            (None, Some(text)) => Content::Text(text),
            _ => Content::Blank,
        },
        _ => Content::Blank,
    }
}

/// Запись пятой версии.
fn cell(data: &[u8]) -> Option<Entry> {
    if *data.first()? != 5 {
        return None;
    }
    let kind = *data.get(1)?;
    let mut input = Bytes::new(data.get(8..)?);
    let flags = input.u32()?;
    let has = |bit: u32| flags >> bit & 1 != 0;
    let mut number = None;
    if has(0) {
        number = Some(decimal(input.array()?));
    }
    for bit in [1, 2] {
        if has(bit) {
            let own = f64::from_le_bytes(input.array()?);
            number = Some(own);
        }
    }
    // Остальные поля — номера по четыре байта, по порядку признаков.
    let mut numbers = [None; 21];
    for bit in 3..=20 {
        if has(bit) {
            // Обрезанная запись сохраняет то, что успели прочитать.
            let Some(own) = input.u32() else {
                break;
            };
            numbers[bit as usize] = Some(own);
        }
    }
    let number = number.filter(|own| own.is_finite());
    // Формат выбирается по виду значения, у списка типов порядок свой.
    let format = match kind {
        10 => numbers[14].or(numbers[13]),
        5 => numbers[15],
        7 => numbers[16],
        3 | 9 => numbers[17],
        6 => numbers[18],
        _ => numbers[13].or(numbers[14]),
    };
    Some(Entry {
        content: content(kind, number, numbers[3], numbers[4]),
        cell_style: numbers[5],
        text_style: numbers[6],
        has_rule: numbers[7].is_some(),
        formula: numbers[9],
        has_control: numbers[10].is_some(),
        format,
        comment: numbers[19],
        is_old: false,
    })
}

/// Запись программ до 2019 года.
fn old(data: &[u8]) -> Option<Entry> {
    let kind = *data.get(1)?;
    let mut input = Bytes::new(data.get(4..)?);
    let flags = u32::from(input.u16()?);
    input.skip(6)?;
    let mut next = |mask: u32| match flags & mask != 0 {
        true => input.u32().map(Some),
        false => Some(None),
    };
    let cell_style = next(0x2)?;
    let text_style = next(0x80)?;
    let rule = next(0x800)?;
    next(0x400)?;
    let format = next(0x4)?;
    let formula = next(0x8)?;
    let comment = next(0x1000)?;
    let text = next(0x10)?;
    let mut number = None;
    for mask in [0x20, 0x40] {
        if flags & mask != 0 {
            number = Some(f64::from_le_bytes(input.array()?));
        }
    }
    let rich = match flags & 0x200 != 0 {
        true => input.u32(),
        false => None,
    };
    Some(Entry {
        content: content(kind, number.filter(|own| own.is_finite()), text, rich),
        cell_style,
        text_style,
        has_rule: rule.is_some(),
        formula,
        has_control: false,
        format,
        comment,
        is_old: true,
    })
}

/// Десятичное число IEEE 754-2008 на 128 битов.
fn decimal(data: [u8; 16]) -> f64 {
    /// Смещение порядка.
    const BIAS: i32 = 0x1820;
    let whole = u128::from_le_bytes(data);
    let mantissa = whole & ((1 << 113) - 1);
    let exponent = (whole >> 113 & 0x3FFF) as i32 - BIAS;
    // Через запись числа округление получается тем же, что при вводе.
    let own: f64 = format!("{mantissa}e{exponent}").parse().unwrap_or(0.0);
    match whole >> 127 {
        0 => own,
        _ => -own,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packed(value: u128, exponent: i32) -> [u8; 16] {
        (value | ((exponent + 0x1820) as u128) << 113).to_le_bytes()
    }

    #[test]
    fn decimals_become_numbers() {
        assert_eq!(decimal(packed(125, -2)), 1.25);
        assert_eq!(decimal(packed(1 << 127 | 7, 0)), -7.0);
        assert_eq!(decimal(packed(1, -1)), 0.1);
    }

    #[test]
    fn a_cell_lists_its_fields_in_order() {
        // Число 1.5 с формулой 4 и числовым форматом 9.
        let mut data = vec![5, 2, 0, 0, 0, 0, 0, 0];
        data.extend((1_u32 | 1 << 9 | 1 << 13).to_le_bytes());
        data.extend(packed(15, -1));
        data.extend(4_u32.to_le_bytes());
        data.extend(9_u32.to_le_bytes());
        let own = cell(&data).unwrap();
        assert_eq!(own.content, Content::Number(1.5));
        assert_eq!((own.formula, own.format), (Some(4), Some(9)));
        assert_eq!(cell(&data[..11]), None);
    }
}
