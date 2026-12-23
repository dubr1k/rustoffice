//! Запись наборов свойств.

use ro_codecs::Moment;
use ro_codecs::bytes::Put;
use ro_properties::Properties;

use super::{
    CODE_PAGE, CREATED, DOCUMENT, EPOCH, IN_DOCUMENT, IN_SUMMARY, MODIFIED, NAMES, SUMMARY,
};
use crate::Storage;

/// Кодировка строк набора: UTF-8.
const PAGE: i16 = 65_001_u16 as i16;

/// Виды основного, дополнительного и своего наборов.
const SUMMARY_KIND: [u8; 16] = [
    0xE0, 0x85, 0x9F, 0xF2, 0xF9, 0x4F, 0x68, 0x10, 0xAB, 0x91, 0x08, 0x00, 0x2B, 0x27, 0xB3, 0xD9,
];
const DOCUMENT_KIND: [u8; 16] = [
    0x02, 0xD5, 0xCD, 0xD5, 0x9C, 0x2E, 0x1B, 0x10, 0x93, 0x97, 0x08, 0x00, 0x2B, 0x2C, 0xF9, 0xAE,
];
const CUSTOM_KIND: [u8; 16] = [
    0x05, 0xD5, 0xCD, 0xD5, 0x9C, 0x2E, 0x1B, 0x10, 0x93, 0x97, 0x08, 0x00, 0x2B, 0x2C, 0xF9, 0xAE,
];

struct Set {
    kind: [u8; 16],
    values: Vec<(u32, Vec<u8>)>,
}

impl Set {
    fn new(kind: [u8; 16]) -> Self {
        let mut page = Vec::new();
        page.put_u32(2);
        page.put(&PAGE.to_le_bytes());
        page.put_u16(0);
        Self {
            kind,
            values: vec![(CODE_PAGE, page)],
        }
    }

    fn text(&mut self, id: u32, text: &str) {
        if text.is_empty() {
            return;
        }
        let mut value = Vec::new();
        value.put_u32(0x1E);
        string(text, &mut value);
        self.push(id, value);
    }

    fn date(&mut self, id: u32, text: &str) {
        let Some(Moment(seconds)) = Moment::parse(text) else {
            return;
        };
        let ticks = seconds.saturating_add(EPOCH).saturating_mul(10_000_000);
        let mut value = Vec::new();
        value.put_u32(0x40);
        value.put(&ticks.max(0).to_le_bytes());
        self.push(id, value);
    }

    /// Значения выравниваются по четырём байтам.
    fn push(&mut self, id: u32, mut value: Vec<u8>) {
        value.resize(value.len().next_multiple_of(4), 0);
        self.values.push((id, value));
    }

    fn bytes(&self) -> Vec<u8> {
        let head = 8 + self.values.len() * 8;
        let size = head + self.values.iter().map(|(_, own)| own.len()).sum::<usize>();
        let mut output = Vec::new();
        output.put_u32(size as u32);
        output.put_u32(self.values.len() as u32);
        let mut place = head;
        for (id, value) in &self.values {
            output.put_u32(*id);
            output.put_u32(place as u32);
            place += value.len();
        }
        for (_, value) in &self.values {
            output.put(value);
        }
        output
    }
}

/// Строка с нулём в конце и длиной в байтах.
fn string(text: &str, output: &mut Vec<u8>) {
    output.put_u32(text.len() as u32 + 1);
    output.put(text.as_bytes());
    output.put_u8(0);
}

fn stream(sets: &[Set]) -> Vec<u8> {
    let mut output = Vec::new();
    output.put_u16(0xFFFE);
    output.put_u16(0);
    output.put_u32(0x0002_0006);
    output.put(&[0; 16]);
    output.put_u32(sets.len() as u32);
    let bodies: Vec<Vec<u8>> = sets.iter().map(Set::bytes).collect();
    let mut place = output.len() + sets.len() * 20;
    for (set, body) in sets.iter().zip(&bodies) {
        output.put(&set.kind);
        output.put_u32(place as u32);
        place += body.len();
    }
    bodies.iter().for_each(|body| output.put(body));
    output
}

/// Записывает свойства в составной файл.
pub fn set_properties(root: &mut Storage, properties: &Properties) {
    let mut summary = Set::new(SUMMARY_KIND);
    for (id, property) in IN_SUMMARY {
        summary.text(id, properties.get(property));
    }
    summary.date(CREATED, &properties.created);
    summary.date(MODIFIED, &properties.modified);
    root.set_stream(SUMMARY, stream(&[summary]));

    let mut document = Set::new(DOCUMENT_KIND);
    for (id, property) in IN_DOCUMENT {
        document.text(id, properties.get(property));
    }
    let mut sets = vec![document];
    if !properties.custom.is_empty() {
        let mut names = Vec::new();
        names.put_u32(properties.custom.len() as u32);
        let mut own = Set::new(CUSTOM_KIND);
        // Первые два номера заняты именами и кодировкой.
        for ((name, value), id) in properties.custom.iter().zip(2..) {
            names.put_u32(id);
            string(name, &mut names);
            let mut data = Vec::new();
            data.put_u32(0x1E);
            string(value, &mut data);
            own.push(id, data);
        }
        own.push(NAMES, names);
        // Имена стоят в наборе первыми.
        own.values.rotate_right(1);
        sets.push(own);
    }
    root.set_stream(DOCUMENT, stream(&sets));
}

#[cfg(test)]
mod tests {
    use ro_properties::Property;

    use super::*;

    #[test]
    fn written_properties_are_read_back() {
        let mut properties = Properties::default();
        "2026-12-22T10:11:12Z".clone_into(&mut properties.created);
        properties.custom = vec![("Отдел".to_owned(), "Качество".to_owned())];
        properties.set(Property::Title, "Отчёт");
        properties.set(Property::Company, "Ромашка");
        let mut root = Storage::default();
        set_properties(&mut root, &properties);
        assert_eq!(crate::properties(&root), properties);
    }
}
