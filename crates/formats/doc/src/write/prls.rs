//! Перечень правок оформления: номер свойства и его значение.

use ro_codecs::bytes::Put;

/// Самая большая длина в двадцатых долях, которую допускает Word.
const FAR: i32 = 31_680;

#[derive(Debug, Clone, Default)]
pub struct Prls(pub Vec<u8>);

impl Prls {
    pub fn byte(&mut self, id: u16, value: u8) {
        self.0.put_u16(id);
        self.0.put_u8(value);
    }

    pub fn flag(&mut self, id: u16, value: Option<bool>) {
        if let Some(value) = value {
            self.byte(id, u8::from(value));
        }
    }

    pub fn word(&mut self, id: u16, value: u16) {
        self.0.put_u16(id);
        self.0.put_u16(value);
    }

    /// Длина со знаком.
    pub fn length(&mut self, id: u16, value: i32) {
        self.0.put_u16(id);
        self.0.put(&length(value).to_le_bytes());
    }

    pub fn long(&mut self, id: u16, value: u32) {
        self.0.put_u16(id);
        self.0.put_u32(value);
    }

    /// Значение со своей длиной.
    pub fn data(&mut self, id: u16, value: &[u8]) {
        self.0.put_u16(id);
        self.0.put_u8(value.len() as u8);
        self.0.put(value);
    }
}

/// Длина в пределах, которые понимает Word.
pub fn length(value: i32) -> i16 {
    value.clamp(-FAR, FAR) as i16
}

/// Длина без знака.
pub fn size(value: i32) -> u16 {
    value.clamp(0, FAR) as u16
}
