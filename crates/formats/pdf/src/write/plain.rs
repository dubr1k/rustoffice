//! Содержимое зашифрованного файла без шифра. Копия живёт только в памяти:
//! по ней файл читают, рисуют и распознают.

use std::collections::HashMap;

use hayro_interpret::hayro_syntax::Pdf;
use hayro_interpret::hayro_syntax::object::{
    Array, Dict, MaybeRef, ObjRef, Object, ObjectIdentifier,
};

use crate::PdfError;
use crate::syntax::{Entries, ObjectId, Trailer, Update, name, reference};

/// Предел вложенности массивов и словарей.
const MAX_DEPTH: usize = 64;

struct Plain {
    update: Update,
    numbers: HashMap<ObjectId, u32>,
    waiting: Vec<(ObjectId, u32)>,
}

/// Собирает файл заново из объектов, до которых можно дойти от каталога.
pub(crate) fn plain(pdf: &Pdf, bytes: &[u8]) -> Result<Vec<u8>, PdfError> {
    let damaged = || PdfError::malformed("trailer");
    let mut own = Plain {
        update: Update::new(1),
        numbers: HashMap::new(),
        waiting: Vec::new(),
    };
    let root = pdf.xref().root_id();
    let mut trailer = Entries::default();
    trailer.set("Root", own.link((root.obj_number, root.gen_number)));
    let known = Trailer::read(bytes);
    let info = known.as_ref().and_then(|known| known.entries.get("Info"));
    if let Some(info) = info.and_then(reference) {
        trailer.set("Info", own.link(info));
    }
    while let Some(((number, generation), place)) = own.waiting.pop() {
        let id = ObjectIdentifier::new(number, generation);
        let body = match pdf.xref().get::<Object<'_>>(id) {
            Some(Object::Stream(stream)) => {
                let data = stream.raw_data();
                let mut body = own.dict(stream.dict(), Some(data.len()), 0)?;
                body.extend_from_slice(b"\nstream\n");
                body.extend_from_slice(&data);
                body.extend_from_slice(b"\nendstream");
                body
            }
            Some(object) => own.object(&object, 0)?,
            // Ссылка в никуда по стандарту и есть пустое значение.
            None => b"null".to_vec(),
        };
        own.update.put(place, body);
    }
    let header = bytes.get(..8).ok_or_else(damaged)?;
    Ok(own.update.into_file(header, trailer))
}

impl Plain {
    fn link(&mut self, id: ObjectId) -> String {
        let number = *self.numbers.entry(id).or_insert_with(|| {
            let number = self.update.reserve();
            self.waiting.push((id, number));
            number
        });
        format!("{number} 0 R")
    }

    fn value(&mut self, value: &MaybeRef<Object<'_>>, depth: usize) -> Result<Vec<u8>, PdfError> {
        match value {
            MaybeRef::Ref(ObjRef {
                obj_number,
                gen_number,
            }) => Ok(self.link((*obj_number, *gen_number)).into_bytes()),
            MaybeRef::NotRef(object) => self.object(object, depth),
        }
    }

    fn object(&mut self, object: &Object<'_>, depth: usize) -> Result<Vec<u8>, PdfError> {
        if depth > MAX_DEPTH {
            return Err(PdfError::malformed("nesting is too deep"));
        }
        Ok(match object {
            Object::Null(_) => b"null".to_vec(),
            Object::Boolean(value) => value.to_string().into_bytes(),
            Object::Number(number) => number.as_f64().to_string().into_bytes(),
            Object::String(text) => {
                let bytes = text.as_bytes().iter();
                let digits: String = bytes.map(|byte| format!("{byte:02X}")).collect();
                format!("<{digits}>").into_bytes()
            }
            Object::Name(known) => name(known.as_ref()).into_bytes(),
            Object::Dict(dict) => self.dict(dict, None, depth)?,
            Object::Array(list) => self.array(list, depth)?,
            // Поток бывает только отдельным объектом.
            Object::Stream(_) => b"null".to_vec(),
        })
    }

    fn array(&mut self, list: &Array<'_>, depth: usize) -> Result<Vec<u8>, PdfError> {
        let mut output = b"[".to_vec();
        for value in list.raw_iter() {
            output.push(b' ');
            output.extend(self.value(&value, depth + 1)?);
        }
        output.extend_from_slice(b" ]");
        Ok(output)
    }

    /// `length` — размер потока, которому принадлежит словарь.
    fn dict(
        &mut self,
        dict: &Dict<'_>,
        length: Option<usize>,
        depth: usize,
    ) -> Result<Vec<u8>, PdfError> {
        let mut output = b"<<".to_vec();
        for (key, value) in dict.entries() {
            if length.is_some() && key.as_ref() == b"Length" {
                continue;
            }
            output.extend(name(key.as_ref()).into_bytes());
            output.push(b' ');
            output.extend(self.value(&value, depth + 1)?);
        }
        if let Some(length) = length {
            output.extend(format!("/Length {length}").into_bytes());
        }
        output.extend_from_slice(b">>");
        Ok(output)
    }
}
