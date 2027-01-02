//! Словарь столбца: числа подряд или строки страницами, обычно сжатыми кодом
//! Хаффмана.

use std::sync::Arc;

use crate::Fault;

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Entries {
    Whole(Vec<i64>),
    Real(Vec<f64>),
    Text(Vec<Arc<str>>),
}

const WRONG: Fault = Fault::Broken("dictionary");
const BEGIN: [u8; 4] = [0xDD, 0xCC, 0xBB, 0xAA];
const END: [u8; 4] = [0xCD, 0xAB, 0xCD, 0xAB];
/// Строки одного набора: старший байт знака общий и записан отдельно.
const ONE_SET: u32 = 0xABA91;

struct Input<'d>(&'d [u8]);

impl<'d> Input<'d> {
    fn take(&mut self, count: usize) -> Result<&'d [u8], Fault> {
        let (own, rest) = self.0.split_at_checked(count).ok_or(WRONG)?;
        self.0 = rest;
        Ok(own)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], Fault> {
        self.take(N)?.try_into().map_err(|_| WRONG)
    }

    fn short(&mut self) -> Result<u32, Fault> {
        self.array().map(u32::from_le_bytes)
    }

    fn long(&mut self) -> Result<usize, Fault> {
        usize::try_from(u64::from_le_bytes(self.array()?)).map_err(|_| WRONG)
    }
}

/// Сжатая страница. Где начинается каждая строка, записано после всех страниц.
struct Packed<'d> {
    data: &'d [u8],
    lengths: &'d [u8],
    bits: usize,
    /// Старший байт знаков. `None` — в коде обе половины знака.
    set: Option<u8>,
}

enum Page<'d> {
    Plain(Vec<Arc<str>>),
    Packed(Packed<'d>),
}

pub(crate) fn read(data: &[u8]) -> Result<Entries, Fault> {
    let mut input = Input(data);
    let kind = input.short()? as i32;
    input.take(6 * 4)?;
    if kind == 2 {
        return strings(&mut input).map(Entries::Text);
    }
    let count = input.long()?;
    let size = input.short()?;
    let values = input.take(count.checked_mul(size as usize).ok_or(WRONG)?)?;
    match (kind, size) {
        (0, 4) => {
            let (own, _) = values.as_chunks::<4>();
            let own = own.iter().map(|own| i64::from(i32::from_le_bytes(*own)));
            Ok(Entries::Whole(own.collect()))
        }
        (0, 8) => {
            let (own, _) = values.as_chunks::<8>();
            let own = own.iter().map(|own| i64::from_le_bytes(*own));
            Ok(Entries::Whole(own.collect()))
        }
        (1, 8) => {
            let (own, _) = values.as_chunks::<8>();
            let own = own.iter().map(|own| f64::from_le_bytes(*own));
            Ok(Entries::Real(own.collect()))
        }
        _ => Err(Fault::Unsupported("dictionary type")),
    }
}

fn strings(input: &mut Input<'_>) -> Result<Vec<Arc<str>>, Fault> {
    input.take(8 + 1 + 8)?;
    let count = input.long()?;
    let mut pages = Vec::new();
    for _ in 0..count {
        pages.push(page(input)?);
    }
    let count = input.long()?;
    if input.short()? != 8 {
        return Err(WRONG);
    }
    let handles = input.take(count.checked_mul(8).ok_or(WRONG)?)?;
    let (handles, _) = handles.as_chunks::<8>();
    let mut starts: Vec<Vec<usize>> = vec![Vec::new(); pages.len()];
    for [a, b, c, d, page @ ..] in handles {
        let page = u32::from_le_bytes(*page) as usize;
        let start = u32::from_le_bytes([*a, *b, *c, *d]) as usize;
        starts.get_mut(page).ok_or(WRONG)?.push(start);
    }
    let mut output = Vec::new();
    for (page, starts) in pages.into_iter().zip(&starts) {
        match page {
            Page::Plain(own) => output.extend(own),
            Page::Packed(own) => own.unpack(starts, &mut output)?,
        }
    }
    Ok(output)
}

fn page<'d>(input: &mut Input<'d>) -> Result<Page<'d>, Fault> {
    input.take(8 + 1 + 8 + 8)?;
    let [is_packed] = input.array()?;
    if input.array()? != BEGIN {
        return Err(WRONG);
    }
    let page = if is_packed == 0 {
        input.take(8)?;
        let used = input.long()?.checked_mul(2).ok_or(WRONG)?;
        let size = input.long()?;
        // Хвост страницы заполнен нулями: это не пустые строки.
        let all = input.take(size)?;
        let (units, _) = all.get(..used).ok_or(WRONG)?.as_chunks::<2>();
        let units: Vec<u16> = units.iter().map(|own| u16::from_le_bytes(*own)).collect();
        let text = String::from_utf16_lossy(&units);
        let mut own: Vec<Arc<str>> = text.split('\0').map(Arc::from).collect();
        own.pop();
        Page::Plain(own)
    } else {
        let bits = input.short()? as usize;
        let kind = input.short()?;
        let size = input.long()?;
        let set = match kind {
            ONE_SET => {
                let [set] = input.array()?;
                Some(set)
            }
            _ => None,
        };
        input.take(4)?;
        let lengths = input.take(128)?;
        input.take(8)?;
        let data = input.take(size)?;
        if bits > data.len() * 8 {
            return Err(WRONG);
        }
        Page::Packed(Packed {
            data,
            lengths,
            bits,
            set,
        })
    };
    if input.array()? != END {
        return Err(WRONG);
    }
    Ok(page)
}

/// Таблица разбора: по следующим битам — знак и длина его кода.
struct Codes {
    table: Vec<(u8, u8)>,
    width: usize,
}

impl Codes {
    /// Длины кодов 256 знаков записаны по полбайта.
    fn new(lengths: &[u8]) -> Result<Self, Fault> {
        let mut known: Vec<(u8, u8)> = lengths
            .iter()
            .flat_map(|own| [own & 15, own >> 4])
            .zip(0..=255)
            .filter(|(length, _)| *length > 0)
            .collect();
        known.sort_unstable();
        let width = usize::from(known.last().ok_or(WRONG)?.0);
        let mut table = vec![(0, 0); 1 << width];
        let mut at = 0;
        // Коды каноничны: короткие раньше, внутри длины — по возрастанию знака.
        for (length, sign) in known {
            let span = 1 << (width - usize::from(length));
            let own = table.get_mut(at..at + span).ok_or(WRONG)?;
            own.fill((sign, length));
            at += span;
        }
        Ok(Self { table, width })
    }
}

impl Packed<'_> {
    fn unpack(&self, starts: &[usize], output: &mut Vec<Arc<str>>) -> Result<(), Fault> {
        let codes = Codes::new(self.lengths)?;
        let mut units: Vec<u16> = Vec::new();
        let mut bytes: Vec<u8> = Vec::new();
        for (at, start) in starts.iter().enumerate() {
            let end = starts.get(at + 1).copied().unwrap_or(self.bits);
            if end > self.bits {
                return Err(WRONG);
            }
            bytes.clear();
            let mut bit = *start;
            while bit < end {
                let (sign, length) = codes.table[self.window(bit, codes.width)];
                if length == 0 {
                    return Err(WRONG);
                }
                bytes.push(sign);
                bit += usize::from(length);
            }
            units.clear();
            match self.set {
                Some(set) => units.extend(bytes.iter().map(|own| u16::from_le_bytes([*own, set]))),
                None => {
                    let (pairs, _) = bytes.as_chunks::<2>();
                    units.extend(pairs.iter().map(|own| u16::from_le_bytes(*own)));
                }
            }
            output.push(String::from_utf16_lossy(&units).into());
        }
        Ok(())
    }

    /// Следующие `width` битов. Байты в потоке переставлены парами.
    fn window(&self, bit: usize, width: usize) -> usize {
        let first = bit / 8;
        let byte = |at: usize| {
            let paired = at ^ 1;
            let at = if paired < self.data.len() { paired } else { at };
            usize::from(self.data.get(at).copied().unwrap_or(0))
        };
        let all = byte(first) << 16 | byte(first + 1) << 8 | byte(first + 2);
        all >> (24 - bit % 8 - width) & ((1 << width) - 1)
    }
}
