//! Таблица свойств фигуры.

use std::collections::BTreeMap;

use ro_codecs::bytes::Put;

use super::put;
use crate::id;
use crate::properties::TABLES;

/// Свойства, значение которых — номер картинки хранилища.
const PICTURES: [u16; 2] = [id::PICTURE, id::FILL_PICTURE];

/// Свойства по возрастанию номеров: другого порядка Office не принимает.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Table {
    simple: BTreeMap<u16, u32>,
    complex: BTreeMap<u16, Vec<u8>>,
}

impl Table {
    pub fn set(&mut self, id: u16, value: u32) {
        self.simple.insert(id, value);
    }

    pub fn signed(&mut self, id: u16, value: i64) {
        let value = value.clamp(i64::from(i32::MIN), i64::from(i32::MAX));
        self.set(id, value as i32 as u32);
    }

    /// Дробь с шестнадцатью двоичными знаками.
    pub fn fraction(&mut self, id: u16, value: f64) {
        self.signed(id, (value * 65_536.0).round() as i64);
    }

    /// Логическое свойство вместе с отметкой, что оно задано.
    pub fn flag(&mut self, id: u16, bit: u32, value: bool) {
        let own = self.simple.entry(id).or_insert(0);
        *own |= 1 << (bit + 16);
        *own = *own & !(1 << bit) | u32::from(value) << bit;
    }

    pub fn data(&mut self, id: u16, data: Vec<u8>) {
        self.simple.insert(id, data.len() as u32);
        self.complex.insert(id, data);
    }

    /// Строка UTF-16 с нулём в конце. Пустая не записывается.
    pub fn text(&mut self, id: u16, text: &str) {
        let text: String = text.chars().filter(|sign| *sign != '\0').collect();
        if !text.is_empty() {
            let mut data = Vec::new();
            data.put_utf16(&text);
            data.put_u16(0);
            self.data(id, data);
        }
    }

    /// Массив элементов по `size` байтов.
    pub fn array(&mut self, id: u16, size: u16, items: &[Vec<u8>]) {
        let mut data = Vec::new();
        data.put_u16(items.len() as u16);
        data.put_u16(items.len() as u16);
        data.put_u16(size);
        items.iter().for_each(|item| data.put(item));
        self.data(id, data);
    }

    pub fn is_empty(&self) -> bool {
        self.simple.is_empty()
    }

    /// Дописывает запись с таблицей.
    pub fn put(&self, output: &mut Vec<u8>) {
        let mut data = Vec::new();
        for (id, value) in &self.simple {
            let mark = if self.complex.contains_key(id) {
                0x8000
            } else if PICTURES.contains(id) {
                0x4000
            } else {
                0
            };
            data.put_u16(id | mark);
            data.put_u32(*value);
        }
        self.complex.values().for_each(|own| data.put(own));
        put(output, (3, self.simple.len() as u16, TABLES[0]), &data);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Properties, Records};

    #[test]
    fn a_table_is_read_back() {
        let mut table = Table::default();
        table.text(id::NAME, "Схема");
        table.flag(id::LINE_FLAGS, 3, false);
        table.fraction(id::ROTATION, 45.5);
        table.set(id::PICTURE, 2);
        let mut data = Vec::new();
        table.put(&mut data);
        let mut own = Properties::default();
        own.add(&Records::new(&data).next().unwrap());
        assert_eq!(own.text(id::NAME).as_deref(), Some("Схема"));
        assert_eq!(own.flag(id::LINE_FLAGS, 3), Some(false));
        assert_eq!(own.flag(id::LINE_FLAGS, 4), None);
        assert_eq!(own.fraction(id::ROTATION), Some(45.5));
        assert_eq!(own.number(id::PICTURE), Some(2));
    }
}
