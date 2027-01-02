//! Распаковка Xpress без таблиц Хаффмана: «Plain LZ77» из MS-XCA.

/// Файл внутри модели: блоки по 64 КиБ и меньше, у каждого два размера.
pub(crate) fn unpack(data: &[u8], limit: usize) -> Option<Vec<u8>> {
    let mut output = Vec::new();
    let mut rest = data;
    while !rest.is_empty() {
        let (head, tail) = rest.split_at_checked(4)?;
        let plain = usize::from(u16::from_le_bytes([head[0], head[1]]));
        let packed = usize::from(u16::from_le_bytes([head[2], head[3]]));
        let (block, tail) = tail.split_at_checked(packed)?;
        if output.len() + plain > limit {
            return None;
        }
        if plain == packed {
            output.extend_from_slice(block);
        } else {
            let end = output.len() + plain;
            inflate(block, &mut output, end)?;
        }
        rest = tail;
    }
    Some(output)
}

struct Input<'d> {
    data: &'d [u8],
    at: usize,
}

impl Input<'_> {
    fn byte(&mut self) -> Option<usize> {
        let own = *self.data.get(self.at)?;
        self.at += 1;
        Some(usize::from(own))
    }

    fn number(&mut self, count: usize) -> Option<usize> {
        let own = self.data.get(self.at..self.at + count)?;
        self.at += count;
        Some(
            own.iter()
                .rev()
                .fold(0, |all, byte| all << 8 | usize::from(*byte)),
        )
    }
}

fn inflate(data: &[u8], output: &mut Vec<u8>, end: usize) -> Option<()> {
    let start = output.len();
    let mut input = Input { data, at: 0 };
    let (mut flags, mut left) = (0, 0);
    // Длины делят байт пополам: второй половиной пользуется следующая.
    let mut half: Option<usize> = None;
    while output.len() < end {
        if left == 0 {
            flags = input.number(4)?;
            left = 32;
        }
        left -= 1;
        if flags >> left & 1 == 0 {
            output.push(input.byte()? as u8);
            continue;
        }
        let token = input.number(2)?;
        let offset = (token >> 3) + 1;
        let mut length = token & 7;
        if length == 7 {
            length = match half.take() {
                Some(at) => usize::from(*data.get(at)?) >> 4,
                None => {
                    half = Some(input.at);
                    input.byte()? & 15
                }
            };
            if length == 15 {
                length = input.byte()?;
                if length == 255 {
                    length = input.number(2)?;
                    if length == 0 {
                        length = input.number(4)?;
                    }
                    length = length.checked_sub(15 + 7)?;
                }
                length += 15;
            }
            length += 7;
        }
        length += 3;
        if offset > output.len() - start || output.len() + length > end {
            return None;
        }
        // Копия может читать то, что сама только что записала.
        for _ in 0..length {
            output.push(output[output.len() - offset]);
        }
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Примеры из раздела 3 документа MS-XCA.
    #[test]
    fn examples_of_the_specification_are_unpacked() {
        let packed = [0x3f, 0, 0, 0]
            .into_iter()
            .chain(*b"abcdefghijklmnopqrstuvwxyz");
        let packed: Vec<u8> = packed.collect();
        let mut output = Vec::new();
        inflate(&packed, &mut output, 26).unwrap();
        assert_eq!(output, b"abcdefghijklmnopqrstuvwxyz");

        let packed = [
            0xff, 0xff, 0xff, 0x1f, 0x61, 0x62, 0x63, 0x17, 0x00, 0x0f, 0xff, 0x26, 0x01,
        ];
        let mut output = Vec::new();
        inflate(&packed, &mut output, 300).unwrap();
        assert_eq!(output, b"abc".repeat(100));
    }

    #[test]
    fn broken_data_is_refused() {
        assert_eq!(unpack(&[1, 2, 3], 100), None);
        assert_eq!(unpack(&[4, 0, 9, 0, 1], 100), None);
        assert_eq!(unpack(&[200, 0, 2, 0, 0, 0], 100), None);
        // Ссылка раньше начала блока.
        let packed = [8, 0, 6, 0, 0xff, 0xff, 0xff, 0xff, 0x08, 0x00];
        assert_eq!(unpack(&packed, 100), None);
    }
}
