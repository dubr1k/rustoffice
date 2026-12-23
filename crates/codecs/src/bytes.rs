//! Последовательное чтение и запись двоичных структур. Порядок байтов —
//! от младшего, как во всех двоичных форматах Office.

/// Место в двоичных данных. Чтение за концом даёт `None`.
#[derive(Debug, Clone, Copy)]
pub struct Bytes<'a> {
    rest: &'a [u8],
}

impl<'a> Bytes<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { rest: data }
    }

    pub fn is_empty(&self) -> bool {
        self.rest.is_empty()
    }

    /// Сколько байтов осталось.
    pub fn len(&self) -> usize {
        self.rest.len()
    }

    /// Непрочитанный остаток.
    pub fn rest(&self) -> &'a [u8] {
        self.rest
    }

    pub fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.rest.split_at_checked(count)?;
        self.rest = rest;
        Some(taken)
    }

    pub fn skip(&mut self, count: usize) -> Option<()> {
        self.take(count).map(|_| ())
    }

    pub fn array<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (taken, rest) = self.rest.split_first_chunk::<N>()?;
        self.rest = rest;
        Some(*taken)
    }

    pub fn u8(&mut self) -> Option<u8> {
        self.array::<1>().map(|[value]| value)
    }

    pub fn u16(&mut self) -> Option<u16> {
        self.array().map(u16::from_le_bytes)
    }

    pub fn i16(&mut self) -> Option<i16> {
        self.array().map(i16::from_le_bytes)
    }

    pub fn u32(&mut self) -> Option<u32> {
        self.array().map(u32::from_le_bytes)
    }

    pub fn i32(&mut self) -> Option<i32> {
        self.array().map(i32::from_le_bytes)
    }

    pub fn u64(&mut self) -> Option<u64> {
        self.array().map(u64::from_le_bytes)
    }

    pub fn f64(&mut self) -> Option<f64> {
        self.array().map(f64::from_le_bytes)
    }

    /// Текст UTF-16 из `count` единиц. Одиночные половины пар заменяются
    /// знаком «�».
    pub fn utf16(&mut self, count: usize) -> Option<String> {
        let data = self.take(count.checked_mul(2)?)?;
        let units = data.as_chunks::<2>().0.iter();
        Some(
            char::decode_utf16(units.map(|unit| u16::from_le_bytes(*unit)))
                .map(|symbol| symbol.unwrap_or(char::REPLACEMENT_CHARACTER))
                .collect(),
        )
    }
}

/// Запись чисел и текста в конец буфера.
pub trait Put {
    fn put(&mut self, data: &[u8]);

    fn put_u8(&mut self, value: u8) {
        self.put(&[value]);
    }

    fn put_u16(&mut self, value: u16) {
        self.put(&value.to_le_bytes());
    }

    fn put_u32(&mut self, value: u32) {
        self.put(&value.to_le_bytes());
    }

    fn put_i32(&mut self, value: i32) {
        self.put(&value.to_le_bytes());
    }

    fn put_f64(&mut self, value: f64) {
        self.put(&value.to_le_bytes());
    }

    /// Единицы UTF-16 без длины.
    fn put_utf16(&mut self, text: &str) {
        for unit in text.encode_utf16() {
            self.put_u16(unit);
        }
    }
}

impl Put for Vec<u8> {
    fn put(&mut self, data: &[u8]) {
        self.extend_from_slice(data);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_was_written_and_stops_at_the_end() {
        let mut data = Vec::new();
        data.put_u16(0x0102);
        data.put_f64(-2.5);
        data.put_utf16("Ж😀");
        let mut bytes = Bytes::new(&data);
        assert_eq!(bytes.u16(), Some(0x0102));
        assert_eq!(bytes.f64(), Some(-2.5));
        assert_eq!(bytes.utf16(3).as_deref(), Some("Ж😀"));
        assert!(bytes.is_empty());
        assert_eq!(bytes.u8(), None);
        assert_eq!(bytes.utf16(usize::MAX), None);
    }
}
