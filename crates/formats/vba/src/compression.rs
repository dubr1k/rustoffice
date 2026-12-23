//! Сжатие MS-OVBA: куски по 4096 байтов, внутри — ссылки назад.

use std::collections::HashMap;

/// Размер распакованного куска.
const CHUNK: usize = 4096;

/// Распаковывает поток. Больше `limit` байтов — отказ. Повреждённый хвост
/// отбрасывается, тогда второе значение — `false`.
pub fn unpack(data: &[u8], limit: usize) -> Option<(Vec<u8>, bool)> {
    let (1, mut rest) = data.split_first().map(|(mark, rest)| (*mark, rest))? else {
        return None;
    };
    let mut output = Vec::new();
    while let Some((header, after)) = rest.split_first_chunk::<2>() {
        let header = u16::from_le_bytes(*header);
        // Три бита подписи постоянны, иначе это уже не кусок.
        if header >> 12 & 7 != 3 {
            return Some((output, false));
        }
        let size = usize::from(header & 0xFFF) + 1;
        let is_whole = size <= after.len();
        let (chunk, next) = after.split_at(size.min(after.len()));
        let start = output.len();
        if header & 0x8000 == 0 {
            output.extend_from_slice(&chunk[..chunk.len().min(CHUNK)]);
        } else if expand(chunk, &mut output, start).is_none() {
            return Some((output, false));
        }
        if output.len() > limit {
            return None;
        }
        if !is_whole {
            return Some((output, false));
        }
        rest = next;
    }
    Some((output, rest.is_empty()))
}

/// Один сжатый кусок. Ссылка указывает только внутрь своего куска.
fn expand(mut chunk: &[u8], output: &mut Vec<u8>, start: usize) -> Option<()> {
    while let Some((flags, rest)) = chunk.split_first() {
        chunk = rest;
        for bit in 0..8 {
            let Some((first, rest)) = chunk.split_first() else {
                return Some(());
            };
            if flags >> bit & 1 == 0 {
                output.push(*first);
                chunk = rest;
                continue;
            }
            let (token, rest) = chunk.split_first_chunk::<2>()?;
            chunk = rest;
            let token = u16::from_le_bytes(*token);
            let written = output.len() - start;
            let length_bits = length_bits(written);
            let length = usize::from(token & ((1 << length_bits) - 1)) + 3;
            let offset = usize::from(token >> length_bits) + 1;
            if offset > written || written + length > CHUNK {
                return None;
            }
            // Ссылка может читать то, что сама же и пишет.
            for at in output.len() - offset..output.len() - offset + length {
                output.push(output[at]);
            }
        }
        if output.len() - start > CHUNK {
            return None;
        }
    }
    Some(())
}

/// Сколько прежних мест проверяется в поисках повтора. Дальше выигрыш мал.
const TRIES: usize = 48;

/// Сжимает данные в поток, который читает Office.
pub fn pack(data: &[u8]) -> Vec<u8> {
    let mut output = vec![1];
    for chunk in data.chunks(CHUNK) {
        let packed = shrink(chunk);
        // Кусок, который не сжался, хранится целиком: он всегда полный.
        let (body, mark) = match packed.len() > CHUNK {
            true => {
                let mut whole = chunk.to_vec();
                whole.resize(CHUNK, 0);
                (whole, 0x3000)
            }
            false => (packed, 0xB000),
        };
        let size = u16::try_from(body.len() - 1).unwrap_or(0xFFF);
        output.extend((mark | size).to_le_bytes());
        output.extend(body);
    }
    output
}

fn shrink(chunk: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(chunk.len() / 2);
    // Где встречались те же три байта.
    let mut known: HashMap<[u8; 3], Vec<usize>> = HashMap::new();
    let mut at = 0;
    while at < chunk.len() {
        let flags_at = output.len();
        output.push(0);
        for bit in 0..8 {
            if at >= chunk.len() {
                break;
            }
            let step = match repeat(chunk, at, &known) {
                Some((offset, length)) => {
                    let bits = length_bits(at);
                    let token = (offset - 1) << bits | (length - 3);
                    output.extend(u16::try_from(token).unwrap_or_default().to_le_bytes());
                    output[flags_at] |= 1 << bit;
                    length
                }
                None => {
                    output.push(chunk[at]);
                    1
                }
            };
            for place in at..at + step {
                if let Some(start) = chunk[place..].first_chunk::<3>() {
                    known.entry(*start).or_default().push(place);
                }
            }
            at += step;
        }
    }
    output
}

/// Самый длинный повтор и расстояние до него.
fn repeat(chunk: &[u8], at: usize, known: &HashMap<[u8; 3], Vec<usize>>) -> Option<(usize, usize)> {
    let places = known.get(chunk[at..].first_chunk::<3>()?)?;
    let longest = (1 << length_bits(at)) + 2;
    let mut best = None;
    for place in places.iter().rev().take(TRIES) {
        let pairs = chunk[at..].iter().zip(&chunk[*place..]).take(longest);
        let length = pairs.take_while(|(one, other)| one == other).count();
        if best.is_none_or(|(_, known)| length > known) {
            best = Some((at - place, length));
        }
    }
    best
}

/// Сколько битов занимает длина: чем дальше от начала куска, тем больше
/// достаётся смещению.
fn length_bits(written: usize) -> u32 {
    let offset_bits = written.max(1).next_power_of_two().trailing_zeros();
    16 - offset_bits.clamp(4, 12)
}
