//! Каталог резервной копии: где лежит каждый файл модели.

use std::collections::HashMap;
use std::sync::Arc;

use ro_codecs::Limits;
use ro_codecs::xml::{NodeId, XmlTree};

use crate::{Fault, xpress};

const SIGNATURE: &str = "STREAM_STORAGE_SIGNATURE_)!@#$%^&*(";
/// Заголовок занимает страницу. Подпись в её начале — 72 байта.
const PAGE: usize = 0x1000;
const MARK: usize = 72;

#[derive(Debug, Clone, Copy)]
struct Entry {
    start: usize,
    size: usize,
}

#[derive(Debug, Clone)]
pub(crate) struct Archive {
    data: Arc<[u8]>,
    /// Файлы по последней части пути. Имена внутри модели не повторяются.
    entries: HashMap<String, Entry>,
    names: Vec<String>,
    is_packed: bool,
    /// У каждого файла в конце четыре байта контрольной суммы.
    has_sums: bool,
    limits: Limits,
}

/// Текст UTF-16 с меткой порядка байтов или без неё.
fn wide(bytes: &[u8]) -> String {
    let (pairs, _) = bytes.as_chunks::<2>();
    let units: Vec<u16> = pairs.iter().map(|own| u16::from_le_bytes(*own)).collect();
    let text = String::from_utf16_lossy(&units);
    text.trim_start_matches('\u{feff}')
        .trim_end_matches('\0')
        .to_owned()
}

pub(crate) fn local(tree: &XmlTree, node: NodeId, name: &str) -> Option<NodeId> {
    tree.elements(node)
        .find(|own| tree.local_name(*own) == name)
}

pub(crate) fn text(tree: &XmlTree, node: NodeId, name: &str) -> String {
    local(tree, node, name).map_or_else(String::new, |own| tree.text(own))
}

fn number(tree: &XmlTree, node: NodeId, name: &str) -> Result<usize, Fault> {
    text(tree, node, name)
        .trim()
        .parse()
        .map_err(|_| Fault::Broken("catalog"))
}

fn is_set(tree: &XmlTree, node: NodeId, name: &str) -> bool {
    text(tree, node, name).trim() == "true"
}

impl Archive {
    pub fn open(data: Arc<[u8]>, limits: Limits) -> Result<Self, Fault> {
        let head = data.get(..PAGE).ok_or(Fault::Broken("header"))?;
        let mark = wide(&head[..MARK]);
        if mark != SIGNATURE {
            return Err(if mark.contains("backup was created") {
                Fault::Unsupported("XPress9 compression")
            } else {
                Fault::Broken("signature")
            });
        }
        let parse = |bytes: &[u8]| {
            let text = wide(bytes);
            XmlTree::parse("model", text.as_bytes(), &limits).map_err(|_| Fault::Broken("catalog"))
        };
        let slice = |start: usize, size: usize| {
            let end = start.checked_add(size).ok_or(Fault::Broken("catalog"))?;
            data.get(start..end).ok_or(Fault::Broken("catalog"))
        };
        let header = parse(&head[MARK..])?;
        let root = header.root();
        if is_set(&header, root, "EncryptionFlag") {
            return Err(Fault::Unsupported("encryption"));
        }
        let has_sums = is_set(&header, root, "ErrorCode");
        let is_packed = is_set(&header, root, "ApplyCompression");
        let catalog = parse(slice(
            number(&header, root, "m_cbOffsetHeader")?,
            number(&header, root, "DataSize")?,
        )?)?;
        let mut places = HashMap::new();
        let mut last = None;
        for node in catalog.elements(catalog.root()) {
            let own = Entry {
                start: number(&catalog, node, "m_cbOffsetHeader")?,
                size: number(&catalog, node, "Size")?,
            };
            places.insert(text(&catalog, node, "Path"), own);
            last = Some(own);
        }
        // Последним идёт журнал: он связывает места с именами файлов.
        let log = last.ok_or(Fault::Broken("catalog"))?;
        let log = slice(log.start, log.size)?;
        let log = log
            .get(..log.len().saturating_sub(if has_sums { 4 } else { 0 }))
            .unwrap_or_default();
        let log = parse(log)?;
        let (mut entries, mut names) = (HashMap::new(), Vec::new());
        for node in log.descendants(log.root()) {
            if log.local_name(node) != "BackupFile" {
                continue;
            }
            let Some(place) = places.get(&text(&log, node, "StoragePath")) else {
                continue;
            };
            let path = text(&log, node, "Path");
            let name = path.rsplit(['\\', '/']).next().unwrap_or_default();
            slice(place.start, place.size)?;
            if entries.insert(name.to_owned(), *place).is_none() {
                names.push(name.to_owned());
            }
        }
        Ok(Self {
            data,
            entries,
            names,
            is_packed,
            has_sums,
            limits,
        })
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.names.iter().map(String::as_str)
    }

    pub fn file(&self, name: &str) -> Result<Vec<u8>, Fault> {
        let own = self
            .entries
            .get(name)
            .ok_or(Fault::Broken("a file is missing"))?;
        // Границы проверены при открытии.
        let data = &self.data[own.start..own.start + own.size];
        let sum = if self.has_sums { 4 } else { 0 };
        let data = data
            .get(..data.len().saturating_sub(sum))
            .unwrap_or_default();
        if !self.is_packed {
            return Ok(data.to_vec());
        }
        let limit = usize::try_from(self.limits.max_part_bytes).unwrap_or(usize::MAX);
        xpress::unpack(data, limit).ok_or(Fault::Broken("compression"))
    }

    pub fn xml(&self, name: &str) -> Result<XmlTree, Fault> {
        let bytes = self.file(name)?;
        let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
        XmlTree::parse(name, bytes, &self.limits).map_err(|_| Fault::Broken("description"))
    }
}
