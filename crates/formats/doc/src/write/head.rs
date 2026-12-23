//! Оглавление: длины частей текста и места таблиц.

use ro_codecs::bytes::Put;

use crate::fib::{WORD, WORD_97};

/// Записи Word 2002: в них есть время примечаний.
const WORD_2002: u16 = 0x0101;
const PLACES: usize = 0x88;
/// С этого места в потоке идёт текст.
pub const TEXT: usize = 2048;
/// Английский: на нём записаны названия стилей.
const LANGUAGE: u16 = 0x0409;

/// Поток таблиц и места каждой из них.
#[derive(Debug)]
pub struct Directory {
    pub stream: Vec<u8>,
    places: Vec<(u32, u32)>,
}

impl Default for Directory {
    fn default() -> Self {
        Self {
            stream: Vec::new(),
            places: vec![(0, 0); PLACES],
        }
    }
}

impl Directory {
    pub fn put(&mut self, index: usize, data: &[u8]) {
        if !data.is_empty() {
            self.places[index] = (self.stream.len() as u32, data.len() as u32);
            self.stream.put(data);
        }
    }

    /// Начало потока текста. `counts` — длины частей, `text` — конец самого
    /// текста, `size` — всего потока.
    pub fn head(&self, counts: &[u32; 7], text: usize, size: usize) -> Vec<u8> {
        let mut output = Vec::new();
        for value in [WORD, WORD_97, 0, LANGUAGE, 0] {
            output.put_u16(value);
        }
        // Есть рисунки, полная запись, таблицы в `1Table`, знаки Юникода.
        output.put_u16(0x0008 | 0x00F0 | 0x0200 | 0x1000);
        output.put_u16(0x00BF);
        output.put(&[0; 10]);
        output.put_u32(TEXT as u32);
        output.put_u32(text as u32);
        output.put_u16(14);
        output.put(&[0; 26]);
        output.put_u16(LANGUAGE);
        output.put_u16(22);
        let [main, footnotes, headers, rest @ ..] = counts;
        for value in [size as u32, 0, 0, *main, *footnotes, *headers, 0] {
            output.put_u32(value);
        }
        rest.iter().for_each(|count| output.put_u32(*count));
        output.put(&[0; 44]);
        output.put_u16(PLACES as u16);
        for (start, size) in &self.places {
            output.put_u32(*start);
            output.put_u32(*size);
        }
        // Номер версии и число быстрых сохранений после полного.
        for value in [2, WORD_2002, 0] {
            output.put_u16(value);
        }
        output
    }
}
