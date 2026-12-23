//! Чтение составного файла с пределами.

use std::io::{Cursor, Read};

use cfb::CompoundFile;
use ro_codecs::{CodecError, Limits};
use ro_i18n::Phrase;

use crate::{Node, Storage};

const MARK: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
/// Глубже настоящие документы папки не вкладывают.
const MAX_DEPTH: usize = 32;

/// Похож ли файл на составной.
pub fn is_compound(bytes: &[u8]) -> bool {
    bytes.starts_with(&MARK)
}

/// Читает всё дерево.
pub fn open(bytes: &[u8], limits: &Limits) -> Result<Storage, CodecError> {
    if bytes.len() as u64 > limits.max_file_bytes {
        return Err(CodecError::Limit {
            what: Phrase::new("размер файла", "file size"),
            limit: limits.max_file_bytes,
        });
    }
    let mut file = CompoundFile::open(Cursor::new(bytes)).map_err(|error| damaged("", error))?;
    let mut root = Storage::new(*file.root_entry().clsid().as_bytes());
    let mut total = 0;
    let entries: Vec<cfb::Entry> = file.walk().take(limits.max_parts + 1).collect();
    if entries.len() > limits.max_parts {
        return Err(CodecError::Limit {
            what: Phrase::new("число потоков", "number of streams"),
            limit: limits.max_parts as u64,
        });
    }
    for entry in entries.iter().filter(|entry| !entry.is_root()) {
        let Some(path) = path_of(entry) else {
            return Err(damaged(entry.name(), "unexpected name"));
        };
        let node = if entry.is_stream() {
            // Несколько записей могут указывать на одни и те же данные,
            // поэтому предел общий.
            let budget = limits
                .max_part_bytes
                .min(limits.max_total_bytes.saturating_sub(total));
            let bytes = stream(&mut file, entry, &path, budget)?;
            total += bytes.len() as u64;
            Node::Stream(bytes.into())
        } else {
            Node::Storage(Storage::new(*entry.clsid().as_bytes()))
        };
        root.set(&path, node);
    }
    Ok(root)
}

fn stream(
    file: &mut CompoundFile<Cursor<&[u8]>>,
    entry: &cfb::Entry,
    path: &str,
    budget: u64,
) -> Result<Vec<u8>, CodecError> {
    if entry.len() > budget {
        return Err(CodecError::Limit {
            what: Phrase::new("размер потока", "stream size"),
            limit: budget,
        });
    }
    let stream = file.open_stream(entry.path());
    let stream = stream.map_err(|error| damaged(path, error))?;
    let mut bytes = Vec::new();
    let read = stream.take(budget).read_to_end(&mut bytes);
    read.map_err(|error| damaged(path, error))?;
    Ok(bytes)
}

/// Путь через `/` при любой системе.
fn path_of(entry: &cfb::Entry) -> Option<String> {
    let mut path = String::new();
    for (depth, part) in entry.path().components().enumerate() {
        match part {
            std::path::Component::RootDir => {}
            std::path::Component::Normal(name) if depth <= MAX_DEPTH => {
                if !path.is_empty() {
                    path.push('/');
                }
                path.push_str(name.to_str()?);
            }
            _ => return None,
        }
    }
    (!path.is_empty()).then_some(path)
}

pub(crate) fn damaged(path: &str, detail: impl std::fmt::Display) -> CodecError {
    let place = if path.is_empty() { "OLE" } else { path };
    // В именах потоков бывают управляющие знаки.
    CodecError::malformed(place.replace(char::is_control, ""), detail)
}
