//! Объекты презентации: где лежит последнее сохранение каждого и как его
//! расшифровать.

use std::collections::BTreeMap;

use ro_codecs::bytes::Bytes;
use ro_encryption::{EncryptionError, Keystream, Password};
use ro_odraw::{Record, Records};

use crate::{PptError, ids, pictures};

/// Отметка защищённого файла в потоке пользователя.
const SECRET: u32 = 0xF3D1_C4DF;

#[derive(Debug, Default)]
pub struct File {
    stream: Vec<u8>,
    pub pictures: Vec<u8>,
    /// Место каждого объекта в потоке.
    objects: BTreeMap<u32, usize>,
    document: u32,
}

/// Одно сохранение файла.
struct Edit {
    last: u32,
    directory: u32,
    document: u32,
    cipher: Option<u32>,
}

impl File {
    /// Собирает файл и возвращает подошедший пароль. `user` — поток, где
    /// записано место последнего сохранения.
    pub fn open(
        stream: Vec<u8>,
        pictures: Vec<u8>,
        user: &[u8],
        passwords: &[Password],
    ) -> Result<(Self, Option<Password>), PptError> {
        let mut file = Self {
            stream,
            pictures,
            ..Self::default()
        };
        let (token, start) = current(user).unwrap_or_default();
        let start = match file.edit(start) {
            Some(_) => start,
            // Без указателя берётся последнее сохранение в потоке.
            None => file.last_edit().ok_or(PptError::Damaged)?,
        };
        let mut cipher = None;
        let mut next = Some(start);
        while let Some(at) = next {
            let Some(edit) = file.edit(at) else {
                break;
            };
            file.directory(edit.directory);
            if at == start {
                file.document = edit.document;
                cipher = edit.cipher.filter(|own| *own != 0);
            }
            // Прежние сохранения лежат раньше, поэтому цикла не бывает.
            next = Some(edit.last).filter(|last| *last > 0 && *last < at);
        }
        let password = match cipher {
            Some(cipher) => Some(file.unlock(cipher, passwords)?),
            None if token == SECRET => return Err(PptError::Damaged),
            None => None,
        };
        Ok((file, password))
    }

    fn edit(&self, at: u32) -> Option<Edit> {
        let record = self.at(at as usize)?;
        if record.kind != ids::EDIT {
            return None;
        }
        let mut input = record.input();
        input.skip(8)?;
        let (last, directory, document) = (input.u32()?, input.u32()?, input.u32()?);
        input.skip(8)?;
        Some(Edit {
            last,
            directory,
            document,
            cipher: input.u32(),
        })
    }

    fn last_edit(&self) -> Option<u32> {
        let records = Records::new(&self.stream);
        let edits = records.filter(|record| record.kind == ids::EDIT);
        // Место записи считается вместе с её заголовком.
        edits.last().map(|record| (record.at - 8) as u32)
    }

    /// Добавляет места объектов. Более позднее сохранение уже прочитано.
    fn directory(&mut self, at: u32) {
        let mut found = Vec::new();
        if let Some(record) = self.at(at as usize)
            && record.kind == ids::DIRECTORY
        {
            let mut input = record.input();
            while let Some(head) = input.u32() {
                for id in (head & 0xF_FFFF..).take((head >> 20) as usize) {
                    let Some(place) = input.u32() else {
                        break;
                    };
                    found.push((id, place as usize));
                }
            }
        }
        for (id, place) in found {
            self.objects.entry(id).or_insert(place);
        }
    }

    fn unlock(&mut self, cipher: u32, passwords: &[Password]) -> Result<Password, PptError> {
        let record = self.object(cipher).ok_or(PptError::Damaged)?;
        if record.kind != ids::CIPHER {
            return Err(PptError::Damaged);
        }
        for password in passwords {
            match Keystream::unlock(record.data, password) {
                Ok(key) => {
                    self.reveal(&key, cipher);
                    return Ok(password.clone());
                }
                Err(EncryptionError::WrongPassword) => {}
                Err(error) => return Err(PptError::Encryption(error)),
            }
        }
        Err(PptError::Locked)
    }

    /// У каждого объекта свой ключ — его номер.
    fn reveal(&mut self, key: &Keystream, cipher: u32) {
        let mut ready = std::collections::HashSet::new();
        for (id, place) in &self.objects {
            // Два номера на одном месте бывают только в повреждённом файле.
            if *id == cipher || !ready.insert(*place) {
                continue;
            }
            let Some(own) = self.stream.get_mut(*place..) else {
                continue;
            };
            let Some(mut head) = own.first_chunk::<8>().copied() else {
                continue;
            };
            key.apply(*id, &mut head);
            let size = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
            let size = size.saturating_add(8).min(own.len());
            key.apply(*id, &mut own[..size]);
        }
        pictures::reveal(&mut self.pictures, key);
    }

    fn at(&self, place: usize) -> Option<Record<'_>> {
        Records::new(self.stream.get(place..)?).next()
    }

    pub fn object(&self, id: u32) -> Option<Record<'_>> {
        self.at(*self.objects.get(&id)?)
    }

    pub fn document(&self) -> Option<Record<'_>> {
        self.object(self.document)
    }
}

/// Отметка защиты и место последнего сохранения.
fn current(user: &[u8]) -> Option<(u32, u32)> {
    let mut input = Bytes::new(user);
    input.skip(12)?;
    input.u32().zip(input.u32())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(kind: u16, numbers: &[u32]) -> Vec<u8> {
        let mut output = vec![0, 0];
        output.extend(kind.to_le_bytes());
        output.extend((numbers.len() as u32 * 4).to_le_bytes());
        output.extend(numbers.iter().flat_map(|own| own.to_le_bytes()));
        output
    }

    #[test]
    fn the_last_edit_wins() {
        let mut stream = record(1, &[10]);
        let second = stream.len() as u32;
        stream.extend(record(2, &[20]));
        let edit = |stream: &mut Vec<u8>, entries: &[u32], last: u32| {
            let directory = stream.len() as u32;
            stream.extend(record(ids::DIRECTORY, entries));
            let at = stream.len() as u32;
            stream.extend(record(ids::EDIT, &[0, 0, last, directory, 1, 0, 0]));
            at
        };
        let first = edit(&mut stream, &[1 | 1 << 20, 0], 0);
        edit(&mut stream, &[1 | 1 << 20, second], first);
        let (file, password) = File::open(stream, Vec::new(), &[], &[]).unwrap();
        assert!(password.is_none());
        assert_eq!(file.document().unwrap().kind, 2);
    }
}
