//! Объект гиперссылки: адрес и место внутри документа.

use ro_codecs::bytes::{Bytes, Put};

const URL: [u8; 4] = [0xE0, 0xC9, 0xEA, 0x79];
const FILE: [u8; 4] = [0x03, 0x03, 0, 0];
/// Продолжения этих номеров.
const URL_REST: [u8; 12] = [
    0xF9, 0xBA, 0xCE, 0x11, 0x8C, 0x82, 0x00, 0xAA, 0x00, 0x4B, 0xA9, 0x0B,
];
const FILE_REST: [u8; 12] = [0, 0, 0, 0, 0xC0, 0, 0, 0, 0, 0, 0, 0x46];

/// Куда ведёт ссылка. Адрес не проверен и не открывается сам.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Hyperlink {
    pub address: Option<String>,
    pub place: Option<String>,
}

fn string(input: &mut Bytes) -> Option<String> {
    let count = input.u32()? as usize;
    let text = input.utf16(count)?;
    Some(until_zero(&text))
}

/// Знаки UTF-16 с нулём в конце.
fn zeroed(text: &str) -> Vec<u8> {
    let mut output = Vec::new();
    output.put_utf16(until_zero(text).as_str());
    output.put_u16(0);
    output
}

fn until_zero(text: &str) -> String {
    text.split('\0').next().unwrap_or_default().to_owned()
}

impl Hyperlink {
    pub fn read(input: &mut Bytes) -> Option<Self> {
        input.skip(4)?;
        let flags = input.u32()?;
        let has = |bit: u32| flags >> bit & 1 != 0;
        if has(4) {
            string(input)?;
        }
        if has(7) {
            string(input)?;
        }
        let address = match (has(0), has(8)) {
            (true, true) => Some(string(input)?),
            (true, false) => Some(moniker(input)?),
            _ => None,
        };
        let place = if has(3) { Some(string(input)?) } else { None };
        let filled = |text: Option<String>| text.filter(|text| !text.is_empty());
        Some(Self {
            address: filled(address),
            place: filled(place),
        })
    }
}

impl Hyperlink {
    /// Дописывает объект ссылки без номера его вида.
    pub fn put(&self, output: &mut Vec<u8>) {
        let has_address = u32::from(self.address.is_some());
        output.put_u32(2);
        let has_place = u32::from(self.place.is_some());
        output.put_u32((has_address * 3) | (has_place << 3));
        if let Some(address) = &self.address {
            put_moniker(address, output);
        }
        if let Some(place) = &self.place {
            let text = zeroed(place);
            output.put_u32(text.len() as u32 / 2);
            output.put(&text);
        }
    }
}

fn put_moniker(address: &str, output: &mut Vec<u8>) {
    if address.contains("://") || address.to_ascii_lowercase().starts_with("mailto:") {
        let text = zeroed(address);
        output.put(&URL);
        output.put(&URL_REST);
        output.put_u32(text.len() as u32);
        output.put(&text);
        return;
    }
    output.put(&FILE);
    output.put(&FILE_REST);
    output.put_u16(0);
    // Короткая запись только из латинских букв, полная идёт за ней.
    let short: String = until_zero(address)
        .chars()
        .map(|sign| if sign.is_ascii() { sign } else { '_' })
        .collect();
    output.put_u32(short.len() as u32 + 1);
    output.put(short.as_bytes());
    output.put(&[0, 0xFF, 0xFF, 0xAD, 0xDE]);
    output.put(&[0; 20]);
    let mut text = Vec::new();
    text.put_utf16(&until_zero(address));
    output.put_u32(text.len() as u32 + 6);
    output.put_u32(text.len() as u32);
    output.put_u16(3);
    output.put(&text);
}

fn moniker(input: &mut Bytes) -> Option<String> {
    let class = input.array::<16>()?;
    if class.starts_with(&URL) {
        let size = input.u32()? as usize;
        let text = Bytes::new(input.take(size)?).utf16(size / 2)?;
        return Some(until_zero(&text));
    }
    if !class.starts_with(&FILE) {
        return None;
    }
    let above = input.u16()?;
    let size = input.u32()? as usize;
    let short = input.take(size)?;
    input.skip(24)?;
    let size = input.u32()? as usize;
    let mut path = if size > 0 {
        let mut own = Bytes::new(input.take(size)?);
        let bytes = own.u32()? as usize;
        own.skip(2)?;
        own.utf16(bytes / 2)?
    } else {
        short.iter().copied().map(char::from).collect()
    };
    path = until_zero(&path);
    // Сколько папок надо подняться от места документа.
    Some("..\\".repeat(usize::from(above.min(64))) + &path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_are_read_back() {
        let address = |text: &str| Some(text.to_owned());
        for link in [
            Hyperlink {
                address: address("https://example.com/a"),
                place: address("part"),
            },
            Hyperlink {
                address: address("отчёты\\год.xls"),
                place: None,
            },
            Hyperlink {
                address: None,
                place: address("Итоги!A1"),
            },
        ] {
            let mut data = Vec::new();
            link.put(&mut data);
            assert_eq!(Hyperlink::read(&mut Bytes::new(&data)), Some(link));
        }
    }
}
