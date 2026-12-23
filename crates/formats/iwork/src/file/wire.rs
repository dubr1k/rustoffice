//! Сообщения Protocol Buffers без описания: поля берутся по номерам.
//!
//! Разбор ленивый и ничего не копирует. Повреждённый хвост сообщения
//! отбрасывается, прочитанные до него поля остаются.

#[derive(Debug, Clone, Copy, Default)]
pub struct Message<'a>(&'a [u8]);

/// Номер поля, запись целиком и вложенное сообщение.
type Field<'a> = (u64, &'a [u8], Option<Message<'a>>);

#[derive(Debug, Clone, Copy)]
enum Value<'a> {
    Number(u64),
    Long([u8; 8]),
    Short([u8; 4]),
    Bytes(&'a [u8]),
}

/// Снимает со среза целое переменной длины.
pub fn varint(data: &mut &[u8]) -> Option<u64> {
    let mut output = 0_u64;
    for shift in (0..64).step_by(7) {
        let (byte, rest) = data.split_first()?;
        *data = rest;
        output |= u64::from(byte & 0x7F) << shift;
        if byte & 0x80 == 0 {
            return Some(output);
        }
    }
    None
}

fn take<'a>(data: &mut &'a [u8], length: usize) -> Option<&'a [u8]> {
    let (own, rest) = data.split_at_checked(length)?;
    *data = rest;
    Some(own)
}

struct Fields<'a>(&'a [u8]);

impl<'a> Iterator for Fields<'a> {
    type Item = (u64, Value<'a>);

    fn next(&mut self) -> Option<Self::Item> {
        if self.0.is_empty() {
            return None;
        }
        let key = varint(&mut self.0)?;
        let value = match key & 7 {
            0 => Value::Number(varint(&mut self.0)?),
            1 => Value::Long(take(&mut self.0, 8)?.try_into().ok()?),
            2 => {
                let length = usize::try_from(varint(&mut self.0)?).ok()?;
                Value::Bytes(take(&mut self.0, length)?)
            }
            5 => Value::Short(take(&mut self.0, 4)?.try_into().ok()?),
            _ => return None,
        };
        Some((key >> 3, value))
    }
}

impl Value<'_> {
    fn number(self) -> Option<u64> {
        match self {
            Self::Number(own) => Some(own),
            Self::Long(own) => Some(u64::from_le_bytes(own)),
            Self::Short(own) => Some(u64::from(u32::from_le_bytes(own))),
            Self::Bytes(_) => None,
        }
    }

    fn float(self) -> Option<f64> {
        let own = match self {
            Self::Long(own) => f64::from_le_bytes(own),
            Self::Short(own) => f64::from(f32::from_le_bytes(own)),
            Self::Number(_) | Self::Bytes(_) => return None,
        };
        own.is_finite().then_some(own)
    }
}

impl<'a> Message<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self(data)
    }

    pub fn raw(self) -> &'a [u8] {
        self.0
    }

    /// Все поля по порядку. `None` — конец сообщения повреждён.
    pub fn fields(self) -> Option<Vec<Field<'a>>> {
        let mut output = Vec::new();
        let mut rest = Fields(self.0);
        while !rest.0.is_empty() {
            let whole = rest.0;
            let (field, value) = rest.next()?;
            let raw = &whole[..whole.len() - rest.0.len()];
            let inner = match value {
                Value::Bytes(own) => Some(Self(own)),
                _ => None,
            };
            output.push((field, raw, inner));
        }
        Some(output)
    }

    fn all(self, field: u64) -> impl Iterator<Item = Value<'a>> {
        let own = Fields(self.0).filter(move |(number, _)| *number == field);
        own.map(|(_, value)| value)
    }

    /// Из повторов одного поля действует последний.
    fn last(self, field: u64) -> Option<Value<'a>> {
        self.all(field).last()
    }

    pub fn has(self, field: u64) -> bool {
        self.all(field).next().is_some()
    }

    pub fn number(self, field: u64) -> Option<u64> {
        self.last(field)?.number()
    }

    /// Четыре байта одним числом.
    pub fn fixed(self, field: u64) -> Option<u32> {
        u32::try_from(self.number(field)?).ok()
    }

    /// Число, которое должно помещаться в место или количество.
    pub fn size(self, field: u64) -> Option<usize> {
        usize::try_from(self.number(field)?).ok()
    }

    pub fn flag(self, field: u64) -> Option<bool> {
        Some(self.number(field)? != 0)
    }

    /// Целое со знаком в дополнительном коде.
    pub fn int(self, field: u64) -> Option<i64> {
        Some(self.number(field)?.cast_signed())
    }

    /// Целое, у которого знак записан младшим битом.
    pub fn zigzag(self, field: u64) -> Option<i64> {
        let own = self.number(field)?;
        Some((own >> 1).cast_signed() ^ -(own & 1).cast_signed())
    }

    pub fn float(self, field: u64) -> Option<f64> {
        self.last(field)?.float()
    }

    pub fn bytes(self, field: u64) -> Option<&'a [u8]> {
        match self.last(field)? {
            Value::Bytes(own) => Some(own),
            _ => None,
        }
    }

    pub fn text(self, field: u64) -> Option<String> {
        let own = self.bytes(field)?;
        Some(String::from_utf8_lossy(own).into_owned())
    }

    pub fn texts(self, field: u64) -> Vec<String> {
        let own = self.messages(field);
        own.map(|own| String::from_utf8_lossy(own.0).into_owned())
            .collect()
    }

    pub fn message(self, field: u64) -> Option<Self> {
        self.bytes(field).map(Self)
    }

    /// Вложенное сообщение по цепочке полей.
    pub fn path(self, fields: &[u64]) -> Option<Self> {
        let mut fields = fields.iter();
        fields.try_fold(self, |own, field| own.message(*field))
    }

    pub fn messages(self, field: u64) -> impl Iterator<Item = Self> {
        self.all(field).filter_map(|value| match value {
            Value::Bytes(own) => Some(Self(own)),
            _ => None,
        })
    }

    /// Номер объекта, на который указывает поле.
    pub fn reference(self, field: u64) -> Option<u64> {
        self.message(field)?.number(1).filter(|id| *id != 0)
    }

    pub fn references(self, field: u64) -> impl Iterator<Item = u64> {
        self.messages(field).filter_map(|own| own.number(1))
    }

    /// Повторяемые дробные числа: и по одному, и сжатым рядом.
    pub fn floats(self, field: u64) -> Vec<f64> {
        let mut output = Vec::new();
        for value in self.all(field) {
            match value {
                Value::Bytes(own) => {
                    let (own, _) = own.as_chunks::<4>();
                    output.extend(own.iter().map(|own| f64::from(f32::from_le_bytes(*own))));
                }
                other => output.extend(other.float()),
            }
        }
        output
    }

    /// Повторяемые целые числа.
    pub fn numbers(self, field: u64) -> Vec<u64> {
        let mut output = Vec::new();
        for value in self.all(field) {
            match value {
                Value::Bytes(mut own) => {
                    output.extend(std::iter::from_fn(|| {
                        (!own.is_empty()).then(|| varint(&mut own))?
                    }));
                }
                other => output.extend(other.number()),
            }
        }
        output
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fields_are_read_by_number() {
        // 1: 150, 2: «да», 3: {1: 7}, 4: -2 в двух записях, 5: 1.5.
        let mut data = vec![0x08, 0x96, 0x01, 0x12, 0x04];
        data.extend("да".as_bytes());
        data.extend([0x1A, 0x02, 0x08, 0x07, 0x20, 0x03, 0x2D]);
        data.extend(1.5_f32.to_le_bytes());
        let own = Message::new(&data);
        assert_eq!(own.number(1), Some(150));
        assert_eq!(own.text(2).as_deref(), Some("да"));
        assert_eq!(own.reference(3), Some(7));
        assert_eq!(own.zigzag(4), Some(-2));
        assert_eq!(own.float(5), Some(1.5));
        assert!(!own.has(6));
    }

    #[test]
    fn a_damaged_tail_does_not_hide_the_start() {
        let own = Message::new(&[0x08, 0x05, 0x12, 0x7F, 0x00]);
        assert_eq!(own.number(1), Some(5));
        assert_eq!(own.text(2), None);
        let own = Message::new(&[0x22, 0x03, 0x01, 0x80, 0x01]);
        assert_eq!(own.numbers(4), vec![1, 128]);
    }
}
