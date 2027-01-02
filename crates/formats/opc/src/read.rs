use std::collections::BTreeMap;
use std::io::{Cursor, Read, Seek};
use std::sync::Arc;

use ro_codecs::{CodecError, Limits};
use ro_i18n::Phrase;
use zip::ZipArchive;

use crate::{Family, OpcError, Package};

/// Сигнатура составного файла OLE. Так выглядят зашифрованные документы OOXML.
const OLE_MAGIC: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
const RATIO_FLOOR: u64 = 1 << 20;

pub(crate) fn open(original: Arc<[u8]>, limits: Limits) -> Result<Package, OpcError> {
    let package = archive(original, limits)?;
    if package.contains("[Content_Types].xml") {
        Ok(package)
    } else {
        Err(OpcError::Foreign(Family::of(&package)))
    }
}

/// Архив с теми же ограничениями, но без требований к содержимому.
pub(crate) fn archive(original: Arc<[u8]>, limits: Limits) -> Result<Package, OpcError> {
    if original.len() as u64 > limits.max_file_bytes {
        return Err(limit(
            Phrase::new("размер файла", "file size"),
            limits.max_file_bytes,
        ));
    }
    if original.starts_with(&OLE_MAGIC) {
        return Err(OpcError::Encrypted);
    }
    let mut archive = ZipArchive::new(Cursor::new(Arc::clone(&original))).map_err(container)?;
    if archive.len() > limits.max_parts {
        return Err(limit(
            Phrase::new("число частей", "number of parts"),
            limits.max_parts as u64,
        ));
    }
    if archive.has_duplicate_names() {
        return Err(OpcError::DuplicatePart("?".into()));
    }
    let names = Names::of(&archive);
    let mut order = Vec::with_capacity(archive.len());
    let mut parts: BTreeMap<String, Arc<[u8]>> = BTreeMap::new();
    let mut folded: BTreeMap<String, ()> = BTreeMap::new();
    let mut total = 0u64;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(|error| match error {
            zip::result::ZipError::UnsupportedArchive(detail) if detail.contains("assword") => {
                OpcError::Encrypted
            }
            other => container(other),
        })?;
        let name = names.plain(&entry.name().map_err(container)?);
        if entry.is_dir() {
            continue;
        }
        check_name(&name)?;
        // OPC сравнивает имена частей без учёта регистра ASCII.
        if folded.insert(name.to_ascii_lowercase(), ()).is_some() {
            return Err(OpcError::DuplicatePart(name));
        }
        let declared = entry.size();
        if declared > limits.max_part_bytes {
            return Err(limit(
                Phrase::new("размер части", "part size"),
                limits.max_part_bytes,
            ));
        }
        let compressed = entry.compressed_size();
        let budget = limits
            .max_part_bytes
            .min(limits.max_total_bytes.saturating_sub(total));
        // Объявленному размеру не верим: читаем не больше бюджета и ещё один байт.
        let mut data = Vec::with_capacity(declared.min(RATIO_FLOOR) as usize);
        // Некоторые программы помечают пустую часть сжатой, но не пишут даже
        // конца сжатых данных. Excel такие файлы открывает.
        if declared > 0 || compressed > 0 {
            entry
                .by_ref()
                .take(budget + 1)
                .read_to_end(&mut data)
                .map_err(|error| CodecError::malformed(name.clone(), error))?;
        }
        let size = data.len() as u64;
        if size > budget {
            return Err(limit(
                Phrase::new("распакованный размер", "unpacked size"),
                budget,
            ));
        }
        if size > RATIO_FLOOR && size / compressed.max(1) > limits.max_ratio {
            return Err(limit(
                Phrase::new("степень сжатия", "compression ratio"),
                limits.max_ratio,
            ));
        }
        total += size;
        order.push(name.clone());
        parts.insert(name, Arc::from(data));
    }
    Ok(Package {
        original,
        order,
        parts,
        changed: BTreeMap::new(),
        limits,
    })
}

/// Как в архиве записаны имена частей.
pub(crate) struct Names {
    /// Все имена с обратными косыми чертами: так пишут старые программы на
    /// .NET, Excel их понимает. Смесь обеих черт остаётся ошибкой.
    is_reversed: bool,
}

impl Names {
    pub fn of<R: Read + Seek>(archive: &ZipArchive<R>) -> Self {
        let all = || archive.file_names().filter_map(Result::ok);
        Self {
            is_reversed: all().any(|name| name == "_rels\\.rels")
                && !all().any(|name| name.contains('/')),
        }
    }

    /// Имя части с обычными косыми чертами.
    pub fn plain(&self, name: &str) -> String {
        const TYPES: &str = "[Content_Types].xml";
        match self.is_reversed {
            true if name.eq_ignore_ascii_case(TYPES) => TYPES.to_owned(),
            true => name.replace('\\', "/"),
            false => name.to_owned(),
        }
    }
}

pub(crate) fn check_name(name: &str) -> Result<(), OpcError> {
    let safe = !name.is_empty()
        && !name.starts_with('/')
        && !name.contains(['\\', '\0', ':'])
        && name
            .split('/')
            .all(|segment| !segment.is_empty() && !segment.trim_end_matches('.').is_empty());
    if safe {
        Ok(())
    } else {
        Err(OpcError::UnsafeName(name.into()))
    }
}

fn limit(what: Phrase, limit: u64) -> OpcError {
    CodecError::Limit { what, limit }.into()
}

pub(crate) fn container(error: impl std::fmt::Display) -> OpcError {
    OpcError::Container(error.to_string())
}
