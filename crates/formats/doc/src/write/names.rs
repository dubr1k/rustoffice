//! Шрифты и рецензенты: в тексте от них только номера.

use ro_codecs::bytes::Put;

const MAX_FONTS: usize = 0x7FF0;
const MAX_AUTHORS: usize = 0x7FFF;
/// Описание шрифта измеряется одним байтом.
const MAX_NAME: usize = 100;
const SYMBOLS: [&str; 5] = [
    "Symbol",
    "Wingdings",
    "Webdings",
    "Wingdings 2",
    "Wingdings 3",
];

#[derive(Debug)]
pub struct Names {
    fonts: Vec<String>,
    authors: Vec<String>,
}

impl Names {
    /// Первым стоит шрифт документа.
    pub fn new(font: &str) -> Self {
        Self {
            fonts: vec![font.to_owned()],
            authors: vec!["Unknown".to_owned()],
        }
    }

    pub fn font(&mut self, name: &str) -> u16 {
        number(&mut self.fonts, name, MAX_FONTS)
    }

    pub fn author(&mut self, name: &str) -> u16 {
        match name.is_empty() {
            true => 0,
            false => number(&mut self.authors, name, MAX_AUTHORS),
        }
    }

    pub fn font_table(&self) -> Vec<u8> {
        let mut output = Vec::new();
        output.put_u16(self.fonts.len() as u16);
        output.put_u16(0);
        for name in &self.fonts {
            let is_symbols = SYMBOLS.contains(&name.as_str());
            let mut own = Vec::new();
            // Шрифт TrueType с переменной шириной, обычной насыщенности.
            own.put_u8(0x06);
            own.put_u16(400);
            own.put_u8(if is_symbols { 2 } else { 0 });
            // Замены нет, описание начертания неизвестно.
            own.put_u8(0);
            own.put(&[0; 34]);
            let units: Vec<u16> = name.encode_utf16().take(MAX_NAME).collect();
            units.iter().for_each(|unit| own.put_u16(*unit));
            own.put_u16(0);
            output.put_u8(own.len() as u8);
            output.put(&own);
        }
        output
    }

    pub fn author_table(&self) -> Vec<u8> {
        strings(&self.authors)
    }

    /// Письма рецензентов: у обычного документа их нет, но таблица обязана
    /// идти вровень с именами.
    pub fn threads(&self) -> Vec<u8> {
        let count = self.authors.len() as u16;
        let mut output = Vec::new();
        for (count, extra) in [(count, 8), (count, 0), (0, 2), (0, 0), (0, 2), (0, 0)] {
            head(&mut output, count, extra);
            for _ in 0..count {
                output.put(&vec![0; 2 + usize::from(extra)]);
            }
        }
        output
    }
}

fn number(known: &mut Vec<String>, name: &str, limit: usize) -> u16 {
    let place = known.iter().position(|own| own == name);
    let place = place.unwrap_or_else(|| {
        if known.len() >= limit {
            return 0;
        }
        known.push(name.to_owned());
        known.len() - 1
    });
    place as u16
}

/// Начало перечня строк: их число и размер данных, приписанных к каждой.
pub fn head(output: &mut Vec<u8>, count: u16, extra: u16) {
    output.put_u16(0xFFFF);
    output.put_u16(count);
    output.put_u16(extra);
}

/// Строка с длиной впереди, не длиннее указанного.
pub fn counted(output: &mut Vec<u8>, text: &str, limit: usize) {
    let units: Vec<u16> = text.encode_utf16().take(limit).collect();
    output.put_u16(units.len() as u16);
    units.iter().for_each(|unit| output.put_u16(*unit));
}

/// Перечень строк без приписанных данных.
pub fn strings<T: AsRef<str>>(list: &[T]) -> Vec<u8> {
    let mut output = Vec::new();
    head(&mut output, list.len() as u16, 0);
    for text in list {
        counted(&mut output, text.as_ref(), 255);
    }
    output
}
