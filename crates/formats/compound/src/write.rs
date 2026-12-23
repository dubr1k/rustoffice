//! Запись составного файла.

use std::io::{Cursor, Write};
use std::time::UNIX_EPOCH;

use cfb::{CompoundFile, Version};
use ro_codecs::{CodecError, Limits};

use crate::read::damaged;
use crate::{Class, Node, Storage, open};

type File = CompoundFile<Cursor<Vec<u8>>>;

/// Собирает файл и читает его обратно: дерево должно совпасть.
///
/// Сектор в 512 байт понимают все версии Office. Время создания не
/// записывается: одинаковое содержимое даёт одинаковый файл.
pub fn write(root: &Storage, limits: &Limits) -> Result<Vec<u8>, CodecError> {
    let file = CompoundFile::create_with_version(Version::V3, Cursor::new(Vec::new()));
    let mut file = file.map_err(|error| damaged("", error))?;
    class(&mut file, "/", root.class)?;
    fill(&mut file, "", root)?;
    file.flush().map_err(|error| damaged("", error))?;
    let bytes = file.into_inner().into_inner();
    let again = open(&bytes, limits)?;
    if is_equal(&again, root) {
        Ok(bytes)
    } else {
        Err(damaged("", "written streams differ"))
    }
}

fn fill(file: &mut File, parent: &str, storage: &Storage) -> Result<(), CodecError> {
    for (name, node) in storage.entries() {
        let path = format!("{parent}/{name}");
        match node {
            Node::Stream(bytes) => {
                let stream = file.create_new_stream(&path);
                let mut stream = stream.map_err(|error| damaged(&path, error))?;
                let written = stream.write_all(bytes).and_then(|()| stream.flush());
                written.map_err(|error| damaged(&path, error))?;
            }
            Node::Storage(storage) => {
                let created = file.create_storage(&path);
                created.map_err(|error| damaged(&path, error))?;
                class(file, &path, storage.class)?;
                fill(file, &path, storage)?;
            }
        }
    }
    Ok(())
}

fn class(file: &mut File, path: &str, class: Class) -> Result<(), CodecError> {
    let done = file
        .set_created_time(path, UNIX_EPOCH)
        .and_then(|()| file.set_modified_time(path, UNIX_EPOCH));
    done.map_err(|error| damaged(path, error))?;
    if class == Class::default() {
        return Ok(());
    }
    let class = digits(class).parse().map_err(|_| damaged(path, "class"))?;
    let done = file.set_storage_clsid(path, class);
    done.map_err(|error| damaged(path, error))
}

/// Запись вида объекта шестнадцатеричными цифрами. Из неё `cfb` собирает свой
/// тип, и отдельная зависимость ради него не нужна.
fn digits(class: Class) -> String {
    class.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Порядок в файле задаёт сам формат, поэтому сравниваются имена.
fn is_equal(one: &Storage, other: &Storage) -> bool {
    one.class == other.class
        && one.entries().count() == other.entries().count()
        && one
            .entries()
            .all(|(name, node)| match (node, other.get(name)) {
                (Node::Stream(one), Some(Node::Stream(other))) => one == other,
                (Node::Storage(one), Some(Node::Storage(other))) => is_equal(one, other),
                _ => false,
            })
}
