//! Чтение наборов свойств.

use ro_codecs::Moment;
use ro_codecs::bytes::Bytes;
use ro_codecs::charset::Charset;
use ro_properties::Properties;

use super::{
    CODE_PAGE, CREATED, DOCUMENT, EPOCH, IN_DOCUMENT, IN_SUMMARY, MODIFIED, NAMES, PROGRAM, SUMMARY,
};
use crate::Storage;

const UTF_16: u32 = 1200;

/// Больше свойств в наборе не читаем.
const MAX_PROPERTIES: u32 = 4096;

enum Value {
    Text(String),
    Date(Moment),
    Other(String),
}

struct Set<'a> {
    data: &'a [u8],
    /// Номер свойства и его место в наборе.
    places: Vec<(u32, usize)>,
    page: u32,
}

impl<'a> Set<'a> {
    /// Наборы потока: в дополнительном их бывает два.
    fn all(stream: &'a [u8]) -> Vec<Self> {
        let mut input = Bytes::new(stream);
        let mut places = Vec::new();
        if input.skip(24).is_some() {
            let count = input.u32().unwrap_or(0).min(2);
            for _ in 0..count {
                input.skip(16);
                places.extend(input.u32());
            }
        }
        let sets = places.into_iter();
        sets.filter_map(|place| Self::new(stream.get(place as usize..)?))
            .collect()
    }

    fn new(data: &'a [u8]) -> Option<Self> {
        let mut input = Bytes::new(data);
        input.skip(4)?;
        let count = input.u32()?.min(MAX_PROPERTIES);
        let mut places = Vec::new();
        for _ in 0..count {
            places.push((input.u32()?, input.u32()? as usize));
        }
        let mut set = Self {
            data,
            places,
            page: 1252,
        };
        let page = set.input(CODE_PAGE).and_then(|mut input| {
            input.skip(4)?;
            input.u16()
        });
        set.page = page.map_or(set.page, u32::from);
        Some(set)
    }

    fn input(&self, id: u32) -> Option<Bytes<'a>> {
        let (_, place) = self.places.iter().find(|(own, _)| *own == id)?;
        Some(Bytes::new(self.data.get(*place..)?))
    }

    fn decode(&self, data: &[u8]) -> String {
        let charset = match self.page {
            65001 => Charset::by_name("utf-8"),
            page => Charset::by_code_page(page),
        };
        let text = match charset {
            Some(charset) => charset.decode(data).0.into_owned(),
            None => String::from_utf8_lossy(data).into_owned(),
        };
        text.trim_end_matches('\0').to_owned()
    }

    fn value(&self, id: u32) -> Option<Value> {
        let mut input = self.input(id)?;
        let kind = input.u16()?;
        input.skip(2)?;
        Some(match kind {
            2 => Value::Other(input.i16()?.to_string()),
            3 => Value::Other(input.i32()?.to_string()),
            5 => Value::Other(input.f64()?.to_string()),
            0x0B => Value::Other((input.u16()? != 0).to_string()),
            0x1E => {
                let size = input.u32()? as usize;
                Value::Text(self.decode(input.take(size)?))
            }
            0x1F => {
                let count = input.u32()? as usize;
                let text = input.utf16(count)?;
                Value::Text(text.trim_end_matches('\0').to_owned())
            }
            0x40 => {
                let ticks = i64::try_from(input.u64()?).ok()?;
                // Ноль означает, что даты нет, а малое число — это
                // продолжительность.
                let seconds = ticks / 10_000_000;
                Value::Date(Moment((seconds > EPOCH).then_some(seconds - EPOCH)?))
            }
            _ => return None,
        })
    }

    fn text(&self, id: u32) -> Option<String> {
        match self.value(id)? {
            Value::Text(text) => Some(text),
            _ => None,
        }
    }

    fn date(&self, id: u32) -> Option<String> {
        match self.value(id)? {
            Value::Date(moment) => Some(iso(moment)),
            _ => None,
        }
    }

    /// Имена своих свойств. Без них набор — обычный.
    fn names(&self) -> Option<Vec<(u32, String)>> {
        let mut input = self.input(NAMES)?;
        let mut names = Vec::new();
        for _ in 0..input.u32()?.min(MAX_PROPERTIES) {
            let id = input.u32()?;
            let size = input.u32()? as usize;
            let name = if self.page == UTF_16 {
                let name = input.utf16(size)?;
                input.skip(size * 2 % 4);
                name
            } else {
                self.decode(input.take(size)?)
            };
            names.push((id, name.trim_end_matches('\0').to_owned()));
        }
        Some(names)
    }
}

fn iso(moment: Moment) -> String {
    let text = moment.to_iso();
    let whole = text.split('.').next().unwrap_or_default();
    format!("{whole}Z")
}

/// Программа, которая записала файл.
pub fn program(root: &Storage) -> Option<String> {
    let sets = Set::all(root.stream(SUMMARY)?);
    sets.first()?.text(PROGRAM)
}

/// Свойства документа. Повреждённые наборы пропускаются: на содержимое они не
/// влияют.
pub fn properties(root: &Storage) -> Properties {
    let mut output = Properties::default();
    let summary = root
        .stream(SUMMARY)
        .map(|own| Set::all(own))
        .unwrap_or_default();
    if let Some(set) = summary.first() {
        for (id, property) in IN_SUMMARY {
            if let Some(text) = set.text(id) {
                output.set(property, &text);
            }
        }
        output.created = set.date(CREATED).unwrap_or_default();
        output.modified = set.date(MODIFIED).unwrap_or_default();
    }
    let document = root
        .stream(DOCUMENT)
        .map(|own| Set::all(own))
        .unwrap_or_default();
    if let Some(set) = document.first() {
        for (id, property) in IN_DOCUMENT {
            if let Some(text) = set.text(id) {
                output.set(property, &text);
            }
        }
    }
    if let Some(set) = document.get(1) {
        for (id, name) in set.names().unwrap_or_default() {
            // Служебные имена Office хранит рядом с пользовательскими.
            if name.starts_with('_') {
                continue;
            }
            let value = match set.value(id) {
                Some(Value::Text(text) | Value::Other(text)) => text,
                Some(Value::Date(moment)) => iso(moment),
                None => continue,
            };
            output.add_custom(&name, &value);
        }
    }
    output
}
