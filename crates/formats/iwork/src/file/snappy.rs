//! Распаковка Snappy, как её применяет iWork: куски с длиной в четырёх байтах,
//! без заголовка потока и контрольных сумм.

use super::draft::varint as varint_to;
use super::wire::varint;

/// Распакованный кусок в файлах не бывает больше 64 КиБ. Запас оставлен на
/// случай другой программы.
const MAX_CHUNK: u64 = 16 << 20;

/// Распаковывает файл `.iwa`. `None` — он повреждён или больше `limit`.
pub fn unpack(mut data: &[u8], limit: u64) -> Option<Vec<u8>> {
    let mut output = Vec::new();
    while let Some(([kind, a, b, c], rest)) = data.split_first_chunk::<4>() {
        let length = usize::from(*a) | usize::from(*b) << 8 | usize::from(*c) << 16;
        let (chunk, rest) = rest.split_at_checked(length)?;
        match kind {
            0 => block(chunk, &mut output, limit)?,
            // Кусок без сжатия.
            1 if output.len() as u64 + length as u64 <= limit => output.extend_from_slice(chunk),
            _ => return None,
        }
        data = rest;
    }
    Some(output)
}

fn block(mut data: &[u8], output: &mut Vec<u8>, limit: u64) -> Option<()> {
    let length = varint(&mut data)?;
    if length > MAX_CHUNK || output.len() as u64 + length > limit {
        return None;
    }
    let start = output.len();
    let end = start + usize::try_from(length).ok()?;
    let number = |bytes: &[u8]| {
        let bytes = bytes.iter().rev();
        bytes.fold(0_usize, |sum, byte| sum << 8 | usize::from(*byte))
    };
    while let Some((tag, rest)) = data.split_first() {
        data = rest;
        let size = usize::from(tag >> 2);
        // Сколько байтов занимает смещение повтора и сколько копировать.
        let (extra, high, length) = match tag & 3 {
            0 => {
                let mut size = size;
                if size >= 60 {
                    let (own, rest) = data.split_at_checked(size - 59)?;
                    size = number(own);
                    data = rest;
                }
                let (own, rest) = data.split_at_checked(size.checked_add(1)?)?;
                if output.len() + own.len() > end {
                    return None;
                }
                output.extend_from_slice(own);
                data = rest;
                continue;
            }
            1 => (1, (size >> 3) << 8, (size & 7) + 4),
            2 => (2, 0, size + 1),
            _ => (4, 0, size + 1),
        };
        let (own, rest) = data.split_at_checked(extra)?;
        data = rest;
        let offset = number(own) | high;
        if offset == 0 || offset > output.len() - start || output.len() + length > end {
            return None;
        }
        // Повтор может читать то, что сам только что записал.
        for _ in 0..length {
            output.push(output[output.len() - offset]);
        }
    }
    (output.len() == end).then_some(())
}

/// Сжимает часть кусками, как их ждёт iWork.
pub fn pack(data: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(data.len() / 2);
    for chunk in data.chunks(1 << 16) {
        let block = squeeze(chunk);
        let length = (block.len() as u32).to_le_bytes();
        output.extend([0, length[0], length[1], length[2]]);
        output.extend(block);
    }
    output
}

/// Ищет повторы по четырём байтам. Куски короткие, поэтому любое смещение
/// помещается в два байта.
fn squeeze(data: &[u8]) -> Vec<u8> {
    const BITS: u32 = 13;
    let mut output = Vec::with_capacity(data.len() / 2 + 8);
    varint_to(&mut output, data.len() as u64);
    let word = |at: usize| data.get(at..at + 4).and_then(|own| own.first_chunk::<4>());
    let mut known = vec![usize::MAX; 1 << BITS];
    let (mut at, mut start) = (0, 0);
    while let Some(own) = word(at) {
        let hash = u32::from_le_bytes(*own).wrapping_mul(0x1E35_A7BD) >> (32 - BITS);
        let found = std::mem::replace(&mut known[hash as usize], at);
        if found == usize::MAX || word(found) != Some(own) {
            at += 1;
            continue;
        }
        let same = data[found..].iter().zip(&data[at..]);
        let mut length = same.take_while(|(a, b)| a == b).count();
        literal(&data[start..at], &mut output);
        let offset = ((at - found) as u16).to_le_bytes();
        at += length;
        while length > 0 {
            let step = length.min(64);
            output.extend([((step - 1) << 2) as u8 | 2, offset[0], offset[1]]);
            length -= step;
        }
        start = at;
    }
    literal(&data[start..], &mut output);
    output
}

fn literal(data: &[u8], output: &mut Vec<u8>) {
    let Some(size) = data.len().checked_sub(1) else {
        return;
    };
    match size {
        0..60 => output.push((size << 2) as u8),
        60..256 => output.extend([60 << 2, size as u8]),
        _ => output.extend([61 << 2, size as u8, (size >> 8) as u8]),
    }
    output.extend_from_slice(data);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packed_data_is_read_back() {
        let mut data: Vec<u8> = (0..200_000_u32)
            .map(|own| (own.wrapping_mul(own) >> 7) as u8)
            .collect();
        data.extend([7; 5_000]);
        let packed = pack(&data);
        assert!(packed.len() < data.len());
        assert_eq!(unpack(&packed, 1 << 20).unwrap(), data);
        assert_eq!(unpack(&pack(b"abc"), 10).unwrap(), b"abc");
        assert!(pack(b"").is_empty());
    }

    fn packed(block: &[u8]) -> Vec<u8> {
        let length = (block.len() as u32).to_le_bytes();
        let mut output = vec![0, length[0], length[1], length[2]];
        output.extend_from_slice(block);
        output
    }

    #[test]
    fn literals_and_copies_are_unpacked() {
        // Три буквы и повтор на девять знаков со смещением три.
        let block = [12, 2 << 2, b'a', b'b', b'c', (5 << 2) | 1, 3];
        let file = packed(&block);
        assert_eq!(unpack(&file, 100).unwrap(), b"abcabcabcabc");
        assert_eq!(unpack(&file, 11), None);
        let twice = [file.clone(), file].concat();
        assert_eq!(unpack(&twice, 100).unwrap().len(), 24);
    }

    #[test]
    fn damaged_chunks_are_refused() {
        assert_eq!(unpack(&packed(&[4, 1, 9]), 100), None);
        assert_eq!(unpack(&packed(&[200, 1, 0, b'a']), 1000), None);
        assert_eq!(unpack(&[0, 9, 0, 0, 1], 100), None);
    }
}
