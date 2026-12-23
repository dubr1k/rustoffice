//! Правки оформления: номер свойства и его значение.

use ro_codecs::bytes::Bytes;

const TABLE: u16 = 0xD608;
const TABS: u16 = 0xC615;

/// Правки из перечня. Обрезанная правка заканчивает его.
#[derive(Debug, Clone)]
pub struct Prls<'a>(Bytes<'a>);

impl<'a> Prls<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self(Bytes::new(data))
    }
}

impl<'a> Iterator for Prls<'a> {
    type Item = (u16, Bytes<'a>);

    fn next(&mut self) -> Option<Self::Item> {
        let id = self.0.u16()?;
        let size = match id >> 13 {
            0 | 1 => 1,
            2 | 4 | 5 => 2,
            3 => 4,
            7 => 3,
            _ if id == TABLE => usize::from(self.0.u16()?).saturating_sub(1),
            _ => match self.0.u8()? {
                255 if id == TABS => {
                    // Длинный перечень табуляций измеряется по содержимому.
                    let mut ahead = self.0;
                    let deleted = usize::from(ahead.u8()?);
                    ahead.skip(deleted * 4)?;
                    2 + deleted * 4 + usize::from(ahead.u8()?) * 3
                }
                size => usize::from(size),
            },
        };
        Some((id, Bytes::new(self.0.take(size)?)))
    }
}

/// Правка в одном слове у куска текста: короткий номер и байт значения.
pub fn short(number: u8) -> Option<u16> {
    Some(match number {
        0x05 => 0x2403,
        0x07 => 0x2405,
        0x08 => 0x2406,
        0x09 => 0x2407,
        0x0C => 0x260A,
        0x18 => 0x2416,
        0x19 => 0x2417,
        0x33 => 0x2431,
        0x41 => 0x0800,
        0x42 => 0x0801,
        0x4D => 0x2A0C,
        0x53 => 0x2A33,
        0x55 => 0x0835,
        0x56 => 0x0836,
        0x57 => 0x0837,
        0x5A => 0x083A,
        0x5B => 0x083B,
        0x5C => 0x083C,
        0x5E => 0x2A3E,
        0x62 => 0x2A42,
        0x68 => 0x2A48,
        0x73 => 0x2A53,
        0x78 => 0x2640,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_of_every_size_are_split() {
        let data = [
            0x35, 0x08, 1, // байт
            0x43, 0x4A, 24, 0, // слово
            0x70, 0x68, 1, 2, 3, 0, // четыре байта
            0x15, 0xC6, 2, 0, 0, // со своей длиной
            0x35, 0x08, // обрезана
        ];
        let sizes = Prls::new(&data).map(|(id, value)| (id, value.len()));
        let expected = [(0x0835, 1), (0x4A43, 2), (0x6870, 4), (0xC615, 2)];
        assert_eq!(sizes.collect::<Vec<_>>(), expected);
    }
}
