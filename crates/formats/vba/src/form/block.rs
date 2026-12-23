//! Блок свойств MS-OFORMS: маска, за ней только записанные значения.

use ro_codecs::bytes::Bytes;

/// Чтение значений с выравниванием от начала элемента.
pub struct Block<'a> {
    data: &'a [u8],
    /// Сколько байтов от начала элемента уже прочитано.
    at: usize,
    /// Маска записанных свойств.
    mask: u64,
}

/// Длина строки и признак, что старшие байты опущены.
#[derive(Clone, Copy, Default)]
pub struct Size(u32);

impl<'a> Block<'a> {
    /// Начинает блок: версия и размер в четырёх байтах, затем маска. Второе
    /// значение — всё, что лежит за блоком.
    pub fn open(data: &'a [u8], is_wide: bool) -> Option<(Self, &'a [u8])> {
        let mut input = Bytes::new(data);
        input.skip(2)?;
        let size = usize::from(input.u16()?);
        let (own, rest) = data.split_at_checked(size + 4)?;
        let (mask, at) = match is_wide {
            true => (input.u64()?, 12),
            false => (u64::from(input.u32()?), 8),
        };
        let block = Self {
            data: own,
            at,
            mask,
        };
        Some((block, rest))
    }

    pub fn has(&self, bit: u32) -> bool {
        self.mask >> bit & 1 == 1
    }

    fn array<const N: usize>(&mut self, alignment: usize) -> Option<[u8; N]> {
        self.at = self.at.next_multiple_of(alignment);
        let taken = self.data.get(self.at..)?.first_chunk::<N>()?;
        self.at += N;
        Some(*taken)
    }

    /// Значение, если оно записано. Внешний `None` — блок оборван.
    pub fn u32(&mut self, bit: u32) -> Option<Option<u32>> {
        if !self.has(bit) {
            return Some(None);
        }
        self.array(4).map(|own| Some(u32::from_le_bytes(own)))
    }

    pub fn u16(&mut self, bit: u32) -> Option<Option<u16>> {
        if !self.has(bit) {
            return Some(None);
        }
        self.array(2).map(|own| Some(u16::from_le_bytes(own)))
    }

    pub fn u8(&mut self, bit: u32) -> Option<Option<u8>> {
        if !self.has(bit) {
            return Some(None);
        }
        self.array(1).map(|[own]| Some(own))
    }

    pub fn size(&mut self, bit: u32) -> Option<Size> {
        Some(Size(self.u32(bit)?.unwrap_or_default()))
    }

    /// Пропускает ненужные значения по четыре байта.
    pub fn skip(&mut self, bits: &[u32]) -> Option<()> {
        for bit in bits {
            self.u32(*bit)?;
        }
        Some(())
    }

    /// Мелкие значения кончились, дальше идут пары чисел и строки.
    pub fn align(&mut self) {
        self.at = self.at.next_multiple_of(4);
    }

    /// Два числа подряд: размер или положение.
    pub fn pair(&mut self, bit: u32) -> Option<Option<[i32; 2]>> {
        if !self.has(bit) {
            return Some(None);
        }
        let [one, other] = [self.array(4)?, self.array(4)?];
        Some(Some([i32::from_le_bytes(one), i32::from_le_bytes(other)]))
    }

    /// Строка заданного размера с добивкой до четырёх байтов.
    pub fn text(&mut self, size: Size) -> Option<String> {
        let length = (size.0 & 0x7FFF_FFFF) as usize;
        let own = self.data.get(self.at..)?.get(..length)?;
        self.at = (self.at + length).next_multiple_of(4);
        Some(decode(own, size.0 >> 31 == 1))
    }

    /// Список строк. У каждой впереди число знаков.
    pub fn texts(&mut self, size: Size) -> Option<Vec<String>> {
        let own = self.data.get(self.at..)?.get(..size.0 as usize)?;
        self.at = (self.at + own.len()).next_multiple_of(4);
        let mut input = Bytes::new(own);
        let mut output = Vec::new();
        while let Some(count) = input.u32() {
            let is_packed = count >> 31 == 1;
            let units = (count & 0x7FFF_FFFF) as usize;
            let length = if is_packed {
                units
            } else {
                units.checked_mul(2)?
            };
            output.push(decode(input.take(length)?, is_packed));
            input.skip(length.next_multiple_of(4) - length);
        }
        Some(output)
    }
}

fn decode(own: &[u8], is_packed: bool) -> String {
    if is_packed {
        return own.iter().copied().map(char::from).collect();
    }
    let text = Bytes::new(own).utf16(own.len() / 2);
    text.unwrap_or_default()
}
