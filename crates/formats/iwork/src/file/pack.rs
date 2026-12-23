//! Сборка файла: меняются только части с исправленными объектами, остальное
//! копируется из исходника.

use std::collections::HashMap;

use ro_opc::OpcError;

use super::{File, Message, draft, find, snappy, wire};
use crate::IworkError;

/// Снимки страниц показывали бы прежний текст.
const PREVIEWS: [&str; 5] = [
    "preview.jpg",
    "preview-web.jpg",
    "preview-micro.jpg",
    "QuickLook/Preview.pdf",
    "QuickLook/Thumbnail.jpg",
];

fn failed(_: OpcError) -> IworkError {
    IworkError::Damaged
}

impl File {
    /// Собирает копию файла с новым содержимым объектов.
    pub fn save(&self, changed: &HashMap<u64, Vec<u8>>) -> Result<Vec<u8>, IworkError> {
        let mut chunks: HashMap<usize, HashMap<u64, &[u8]>> = HashMap::new();
        for (id, own) in changed {
            let place = self.objects.get(id).ok_or(IworkError::Damaged)?;
            let list = chunks.entry(place.chunk).or_default();
            list.insert(*id, own);
        }
        let mut package = self.package.clone();
        let mut inner = self.inner.clone();
        for (index, own) in chunks {
            let bytes = rebuilt(&self.chunks[index], &own).ok_or(IworkError::Damaged)?;
            let name = &self.names[index];
            let target = inner.as_mut().map_or(&mut package, |own| &mut own.1);
            target.replace(name, snappy::pack(&bytes)).map_err(failed)?;
        }
        if let Some((name, inner)) = inner {
            let bytes = inner.to_bytes().map_err(failed)?;
            package.replace(&name, bytes).map_err(failed)?;
        }
        for tail in PREVIEWS {
            let name = find(&package, tail).filter(|name| !name.contains("Data/"));
            if let Some(name) = name.map(str::to_owned) {
                package.remove_entry(&name);
            }
        }
        package.to_bytes().map_err(failed)
    }
}

/// Распакованная часть с новыми сообщениями. Длина каждого записана в
/// заголовке объекта.
fn rebuilt(bytes: &[u8], changed: &HashMap<u64, &[u8]>) -> Option<Vec<u8>> {
    /// Поля заголовка: описания сообщений и длина в каждом из них.
    const INFO: u64 = 2;
    const LENGTH: u64 = 3;
    let mut output = Vec::with_capacity(bytes.len());
    let mut rest = bytes;
    while !rest.is_empty() {
        let length = usize::try_from(wire::varint(&mut rest)?).ok()?;
        let (head, tail) = rest.split_at_checked(length)?;
        let own = Message::new(head);
        let lengths: Option<Vec<usize>> = own.messages(INFO).map(|own| own.size(LENGTH)).collect();
        let lengths = lengths?;
        let whole = lengths
            .iter()
            .try_fold(0_usize, |sum, own| sum.checked_add(*own))?;
        let (messages, tail) = tail.split_at_checked(whole)?;
        rest = tail;
        let fresh = own.number(1).and_then(|id| changed.get(&id));
        // Поправки к другим версиям документа не трогаются.
        let fresh = fresh.filter(|_| !own.flag(3).unwrap_or(false));
        let Some(fresh) = fresh else {
            draft::varint(&mut output, length as u64);
            output.extend_from_slice(head);
            output.extend_from_slice(messages);
            continue;
        };
        let mut header = draft::Draft::default();
        let mut is_first = true;
        for (field, raw, inner) in own.fields()? {
            match inner.filter(|_| field == INFO && std::mem::take(&mut is_first)) {
                Some(own) => {
                    let own = own.with_numbers(&[(LENGTH, fresh.len() as u64)])?;
                    header.bytes(INFO, &own);
                }
                None => header.raw(raw),
            }
        }
        let header = header.finish();
        draft::varint(&mut output, header.len() as u64);
        output.extend_from_slice(&header);
        output.extend_from_slice(fresh);
        output.extend_from_slice(messages.get(*lengths.first()?..)?);
    }
    Some(output)
}

/// Файл из готовых объектов: номер, вид и сообщение.
#[cfg(test)]
pub fn sample(objects: &[(u64, u32, Vec<u8>)]) -> Vec<u8> {
    let parts = objects
        .iter()
        .map(|(id, kind, own)| tests::object(*id, *kind, own));
    let part = snappy::pack(&parts.collect::<Vec<_>>().concat());
    ro_opc::build_archive([("Index/Document.iwa".to_owned(), part)]).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    pub fn object(id: u64, kind: u32, message: &[u8]) -> Vec<u8> {
        let mut info = draft::Draft::default();
        info.number(1, u64::from(kind));
        info.number(3, message.len() as u64);
        let mut head = draft::Draft::default();
        head.number(1, id);
        head.bytes(2, &info.finish());
        let head = head.finish();
        let mut output = Vec::new();
        draft::varint(&mut output, head.len() as u64);
        output.extend(head);
        output.extend_from_slice(message);
        output
    }

    #[test]
    fn only_the_changed_object_is_rewritten() {
        let bytes = [
            object(1, 2001, b"abc"),
            object(2, 2001, b"old"),
            object(3, 2001, b""),
        ]
        .concat();
        let fresh: &[u8] = &[7; 200];
        let own = rebuilt(&bytes, &HashMap::from([(2, fresh)])).unwrap();
        let expected = [
            object(1, 2001, b"abc"),
            object(2, 2001, fresh),
            object(3, 2001, b""),
        ]
        .concat();
        assert_eq!(own, expected);
        assert_eq!(rebuilt(&bytes[..bytes.len() - 1], &HashMap::new()), None);
    }
}
