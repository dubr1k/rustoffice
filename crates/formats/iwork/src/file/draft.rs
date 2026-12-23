//! Запись сообщений Protocol Buffers. Поля, смысл которых неизвестен,
//! переносятся как есть.

use super::Message;

#[derive(Debug, Default)]
pub struct Draft(Vec<u8>);

/// Дописывает целое переменной длины.
pub fn varint(output: &mut Vec<u8>, mut value: u64) {
    while value > 0x7F {
        output.push(value as u8 | 0x80);
        value >>= 7;
    }
    output.push(value as u8);
}

impl Draft {
    pub fn number(&mut self, field: u64, value: u64) {
        varint(&mut self.0, field << 3);
        varint(&mut self.0, value);
    }

    pub fn bytes(&mut self, field: u64, value: &[u8]) {
        varint(&mut self.0, field << 3 | 2);
        varint(&mut self.0, value.len() as u64);
        self.0.extend_from_slice(value);
    }

    /// Поле вместе с его номером, взятое из другого сообщения.
    pub fn raw(&mut self, field: &[u8]) {
        self.0.extend_from_slice(field);
    }

    pub fn finish(self) -> Vec<u8> {
        self.0
    }
}

impl Message<'_> {
    /// То же сообщение с новыми числами в полях. Поля, которого не было,
    /// встаёт в конец. `None` — сообщение повреждено, менять его нельзя.
    pub fn with_numbers(self, values: &[(u64, u64)]) -> Option<Vec<u8>> {
        let mut output = Draft::default();
        for (field, raw, _) in self.fields()? {
            if values.iter().all(|own| own.0 != field) {
                output.raw(raw);
            }
        }
        for (field, value) in values {
            output.number(*field, *value);
        }
        Some(output.finish())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_fields_survive_a_change() {
        let mut own = Draft::default();
        own.number(1, 300);
        own.bytes(9, "ёж".as_bytes());
        let own = own.finish();
        let changed = Message::new(&own)
            .with_numbers(&[(1, 5), (2, 1 << 40)])
            .unwrap();
        let changed = Message::new(&changed);
        assert_eq!(
            (changed.number(1), changed.number(2)),
            (Some(5), Some(1 << 40))
        );
        assert_eq!(changed.text(9).as_deref(), Some("ёж"));
        assert_eq!(Message::new(&own[..own.len() - 1]).with_numbers(&[]), None);
    }
}
