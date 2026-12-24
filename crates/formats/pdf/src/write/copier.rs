//! Перенос объектов из одного файла в другой вместе со всем, на что они
//! ссылаются.

use std::collections::{HashMap, HashSet};

use hayro_interpret::hayro_syntax::object::{Object, ObjectIdentifier};
use hayro_interpret::hayro_syntax::xref::XRef;

use super::STRUCTURE;
use crate::PdfError;
use crate::syntax::{Entries, ObjectId, Update, name, reference, relink};

/// Тексты элемента структуры: они повторяют содержимое страницы.
const SPOKEN: [&str; 5] = ["Alt", "ActualText", "E", "T", "Pg"];

pub(super) struct Copier<'a> {
    xref: &'a XRef,
    numbers: HashMap<ObjectId, u32>,
    /// Объекты, на которые уже сослались, но которые ещё не перенесены.
    waiting: Vec<(ObjectId, u32)>,
    dropped: HashSet<ObjectId>,
    changed: HashMap<ObjectId, Vec<u8>>,
}

impl<'a> Copier<'a> {
    pub fn new(xref: &'a XRef) -> Self {
        Self {
            xref,
            numbers: HashMap::new(),
            waiting: Vec::new(),
            dropped: HashSet::new(),
            changed: HashMap::new(),
        }
    }

    pub fn contains(&self, id: ObjectId) -> bool {
        self.numbers.contains_key(&id)
    }

    /// Объект не переносится, ссылки на него исчезают.
    pub fn leave(&mut self, id: ObjectId) {
        self.dropped.insert(id);
    }

    /// Объект уже записан под этим номером.
    pub fn assign(&mut self, id: ObjectId, number: u32) {
        self.dropped.remove(&id);
        self.numbers.entry(id).or_insert(number);
    }

    /// Новое содержимое объекта, ссылки в нём прежние.
    pub fn change(&mut self, id: ObjectId, body: Vec<u8>) {
        self.changed.insert(id, body);
    }

    /// Значение с номерами объектов нового файла.
    pub fn value(&mut self, raw: &[u8], update: &mut Update) -> Result<Vec<u8>, PdfError> {
        let mut link = |id: ObjectId| {
            if self.dropped.contains(&id) {
                return None;
            }
            let number = *self.numbers.entry(id).or_insert_with(|| {
                let number = update.reserve();
                self.waiting.push((id, number));
                number
            });
            Some(format!("{number} 0 R"))
        };
        relink(raw, &mut link).ok_or(PdfError::Unsupported(STRUCTURE))
    }

    /// Переносит всё, на что есть ссылки.
    pub fn finish(&mut self, update: &mut Update) -> Result<(), PdfError> {
        while let Some((id, number)) = self.waiting.pop() {
            let body = self.body(id, update)?;
            update.put(number, body);
        }
        Ok(())
    }

    fn body(&mut self, id: ObjectId, update: &mut Update) -> Result<Vec<u8>, PdfError> {
        if let Some(body) = self.changed.remove(&id) {
            return self.value(&body, update);
        }
        let xref = self.xref;
        let object = xref.get::<Object<'_>>(ObjectIdentifier::new(id.0, id.1));
        let parse = |data: &[u8]| match data {
            [] => Some(Entries::default()),
            data => Entries::parse(data),
        };
        let unsupported = || PdfError::Unsupported(STRUCTURE);
        Ok(match object {
            Some(Object::Dict(dict)) => {
                let mut entries = parse(dict.data()).ok_or_else(unsupported)?;
                self.hush(&mut entries);
                self.value(&entries.to_bytes(), update)?
            }
            Some(Object::Stream(stream)) => {
                let data = stream.raw_data();
                let mut entries = parse(stream.dict().data()).ok_or_else(unsupported)?;
                entries.set("Length", data.len().to_string());
                let mut body = self.value(&entries.to_bytes(), update)?;
                body.extend_from_slice(b"\nstream\n");
                body.extend_from_slice(&data);
                body.extend_from_slice(b"\nendstream");
                body
            }
            Some(Object::Array(list)) => self.value(&super::bracketed(list.data()), update)?,
            Some(Object::String(text)) => {
                let bytes = text.as_bytes().iter();
                let digits: String = bytes.map(|byte| format!("{byte:02X}")).collect();
                format!("<{digits}>").into_bytes()
            }
            Some(Object::Name(known)) => name(known.as_ref()).into_bytes(),
            Some(Object::Number(number)) => number.as_f64().to_string().into_bytes(),
            Some(Object::Boolean(value)) => value.to_string().into_bytes(),
            // Ссылка в никуда по стандарту и есть пустое значение.
            Some(Object::Null(_)) | None => b"null".to_vec(),
        })
    }

    /// Убирает из структуры документа текст страницы, которой больше нет.
    fn hush(&self, entries: &mut Entries) {
        let page = entries.get("Pg").and_then(reference);
        if page.is_some_and(|page| self.dropped.contains(&page)) {
            SPOKEN.iter().for_each(|key| entries.remove(key));
        }
    }
}

/// Ссылки из массива. Другие значения пропускаются.
pub(super) fn links(list: &[Vec<u8>]) -> impl Iterator<Item = ObjectId> + '_ {
    list.iter().filter_map(|value| reference(value))
}
