//! Записи потока: простые, составные и строки.

use ro_codecs::bytes::Put;
use ro_odraw::write::{container, put};

use crate::ids;

/// Простая запись.
pub fn atom(kind: u16, instance: u16, data: &[u8]) -> Vec<u8> {
    versioned(0, kind, instance, data)
}

/// Простая запись с номером версии.
pub fn versioned(version: u8, kind: u16, instance: u16, data: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(data.len() + 8);
    put(&mut output, (version, instance, kind), data);
    output
}

/// Запись из других записей. Пустая не записывается.
pub fn list(kind: u16, instance: u16, data: &[u8]) -> Vec<u8> {
    match data.is_empty() {
        true => Vec::new(),
        false => container(kind, instance, data),
    }
}

/// Строка без служебных знаков. Предел считается в словах UTF-16.
pub fn string(instance: u16, text: &str, limit: usize) -> Vec<u8> {
    let mut data = Vec::new();
    units(text, limit).for_each(|unit| data.put_u16(unit));
    atom(ids::STRING, instance, &data)
}

fn units(text: &str, limit: usize) -> impl Iterator<Item = u16> {
    let mut count = 0;
    let symbols = text.chars().filter(|own| !own.is_control());
    let fits = symbols.take_while(move |own| {
        count += own.len_utf16();
        count <= limit
    });
    fits.collect::<String>()
        .encode_utf16()
        .collect::<Vec<u16>>()
        .into_iter()
}

/// Данные новых версий PowerPoint под своей меткой.
pub fn tagged(name: &str, data: &[u8]) -> Vec<u8> {
    let own = [string(0, name, 32), atom(ids::TAG_DATA, 0, data)].concat();
    container(ids::TAGS, 0, &container(ids::TAG, 0, &own))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_string_never_splits_a_symbol() {
        // Знак вне основной плоскости занимает два слова и в предел не входит.
        assert_eq!(string(0, "a\u{1F600}", 2).len(), 10);
        assert_eq!(string(0, "a\nb", 9).len(), 12);
    }
}
