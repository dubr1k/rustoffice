//! Записи ASN.1: метка, длина и содержимое.

pub const INTEGER: u8 = 0x02;
pub const OCTETS: u8 = 0x04;
pub const OID: u8 = 0x06;
pub const SEQUENCE: u8 = 0x30;
pub const SET: u8 = 0x31;
/// Метки по месту: `[0]` и `[1]`.
pub const FIRST: u8 = 0xA0;
pub const SECOND: u8 = 0xA1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tlv<'d> {
    pub tag: u8,
    pub content: &'d [u8],
    /// Вся запись вместе с меткой и длиной.
    pub raw: &'d [u8],
}

impl<'d> Tlv<'d> {
    /// Первая запись и всё, что после неё. Запись неопределённой длины не
    /// читается: в PDF она запрещена.
    pub fn split(data: &'d [u8]) -> Option<(Self, &'d [u8])> {
        let (tag, first) = (*data.first()?, *data.get(1)?);
        if tag & 0x1F == 0x1F {
            return None;
        }
        let (length, head) = match first {
            0..=0x7F => (usize::from(first), 2),
            0x81..=0x84 => {
                let count = usize::from(first & 0x7F);
                let bytes = data.get(2..2 + count)?;
                let length = bytes
                    .iter()
                    .fold(0_usize, |length, byte| length << 8 | usize::from(*byte));
                (length, 2 + count)
            }
            _ => return None,
        };
        let end = head.checked_add(length)?;
        let own = Self {
            tag,
            content: data.get(head..end)?,
            raw: &data[..end],
        };
        Some((own, &data[end..]))
    }

    pub fn first(data: &'d [u8]) -> Option<Self> {
        Some(Self::split(data)?.0)
    }

    /// Записи внутри этой. На повреждённой чтение заканчивается.
    pub fn parts(&self) -> Parts<'d> {
        Parts(self.content)
    }

    /// Содержимое, если метка совпала.
    pub fn of(self, tag: u8) -> Option<&'d [u8]> {
        (self.tag == tag).then_some(self.content)
    }
}

#[derive(Clone)]
pub struct Parts<'d>(&'d [u8]);

impl<'d> Parts<'d> {
    /// Следующая запись, только если у неё эта метка.
    pub fn pull(&mut self, tag: u8) -> Option<Tlv<'d>> {
        let (own, rest) = Tlv::split(self.0)?;
        if own.tag != tag {
            return None;
        }
        self.0 = rest;
        Some(own)
    }
}

impl<'d> Iterator for Parts<'d> {
    type Item = Tlv<'d>;

    fn next(&mut self) -> Option<Tlv<'d>> {
        let (own, rest) = Tlv::split(self.0)?;
        self.0 = rest;
        Some(own)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_records_are_read() {
        let data = [0x30, 0x06, 0x02, 0x01, 0x05, 0x04, 0x01, 0xFF, 0x00, 0x00];
        let whole = Tlv::first(&data).unwrap();
        assert_eq!(whole.raw.len(), 8);
        let mut parts = whole.parts();
        assert_eq!(parts.pull(OCTETS), None);
        assert_eq!(parts.pull(INTEGER).unwrap().content, [5]);
        assert_eq!(parts.pull(OCTETS).unwrap().content, [0xFF]);
        assert_eq!(parts.next(), None);
    }

    #[test]
    fn a_broken_length_is_refused() {
        assert_eq!(Tlv::first(&[0x30, 0x05, 0x01]), None);
        assert_eq!(Tlv::first(&[0x30, 0x80, 0x00, 0x00]), None);
        let huge = [0x30, 0x84, 0xFF, 0xFF, 0xFF, 0xFF, 0x00];
        assert_eq!(Tlv::first(&huge), None);
    }
}
