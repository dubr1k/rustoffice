//! Защита листа, книги и отдельных областей.
//!
//! Пароля в файле нет, только его отпечаток: старый короткий или новый с
//! солью. Оба переносятся без изменений.

use ro_codecs::base64;
use ro_codecs::bytes::{Bytes, Put};

use crate::ids;
use crate::record::{Fields, PutFields, bits, put};
use crate::view::{ranges, sqref};
use crate::xml::{Element, Tag};

/// Запреты листа в порядке записи и их обычное значение в XLSX.
const LOCKS: [(&str, bool); 15] = [
    ("objects", false),
    ("scenarios", false),
    ("formatCells", true),
    ("formatColumns", true),
    ("formatRows", true),
    ("insertColumns", true),
    ("insertRows", true),
    ("insertHyperlinks", true),
    ("deleteColumns", true),
    ("deleteRows", true),
    ("selectLockedCells", false),
    ("sort", true),
    ("autoFilter", true),
    ("pivotTables", true),
    ("selectUnlockedCells", false),
];

/// Отпечаток пароля: алгоритм, хеш, соль и число повторов.
#[derive(Debug, Clone, Default)]
pub struct Hash {
    algorithm: String,
    hash: Vec<u8>,
    salt: Vec<u8>,
    spins: u32,
}

/// Имена атрибутов отпечатка у защиты листа, книги и исправлений.
type Names = [&'static str; 4];

const PLAIN: Names = ["algorithmName", "hashValue", "saltValue", "spinCount"];
const BOOK: Names = [
    "workbookAlgorithmName",
    "workbookHashValue",
    "workbookSaltValue",
    "workbookSpinCount",
];
const REVISIONS: Names = [
    "revisionsAlgorithmName",
    "revisionsHashValue",
    "revisionsSaltValue",
    "revisionsSpinCount",
];

impl Hash {
    fn read(input: &mut Bytes, spins: u32) -> Option<Self> {
        let mut buffer = || {
            let size = input.u32()?;
            input.take(size as usize).map(<[u8]>::to_vec)
        };
        let (hash, salt) = (buffer()?, buffer()?);
        Some(Self {
            algorithm: input.string()?,
            hash,
            salt,
            spins,
        })
    }

    fn put(&self, output: &mut Vec<u8>) {
        for part in [&self.hash, &self.salt] {
            output.put_u32(part.len() as u32);
            output.put(part);
        }
        output.put_maybe((!self.hash.is_empty()).then_some(self.algorithm.as_str()));
    }

    fn write(&self, tag: Tag, names: Names) -> Tag {
        if self.hash.is_empty() {
            return tag;
        }
        let encode = |part: &[u8]| {
            let mut text = String::new();
            base64::encode(part, &mut text);
            text
        };
        tag.text(names[0], &self.algorithm)
            .with(names[1], encode(&self.hash))
            .with(names[2], encode(&self.salt))
            .with(names[3], self.spins)
    }

    fn of(element: Element, names: Names) -> Option<Self> {
        let decode = |name: &str| base64::decode(element.attribute(name)?.trim());
        Some(Self {
            algorithm: element.attribute(names[0])?.into_owned(),
            hash: decode(names[1]).filter(|hash| !hash.is_empty())?,
            salt: decode(names[2]).unwrap_or_default(),
            spins: element.number(names[3]).unwrap_or(0),
        })
    }
}

fn verifier(tag: Tag, name: &str, value: u16) -> Tag {
    tag.maybe(name, (value != 0).then(|| format!("{value:04X}")))
}

fn short(element: Element, name: &str) -> u16 {
    let text = element.attribute(name).unwrap_or_default();
    u16::from_str_radix(text.trim(), 16).unwrap_or(0)
}

/// Отпечаток из записи, которая идёт перед самой защитой листа.
pub fn read_sheet_hash(mut input: Bytes) -> Option<Hash> {
    let spins = input.u32()?;
    input.skip(16 * 4)?;
    Hash::read(&mut input, spins)
}

pub fn read_sheet(mut input: Bytes, hash: Option<Hash>) -> Option<String> {
    let password = input.u16()?;
    let is_locked = input.u32()? != 0;
    let mut tag = verifier(Tag::new("sheetProtection"), "password", password);
    if let Some(hash) = hash {
        tag = hash.write(tag, PLAIN);
    }
    tag = tag.on("sheet", is_locked);
    for (name, default) in LOCKS {
        // В записи отмечено разрешённое, а в разметке запрещённое.
        let is_forbidden = input.u32()? == 0;
        tag = tag.maybe(
            name,
            (is_forbidden != default).then_some(u8::from(is_forbidden)),
        );
    }
    let mut output = String::new();
    tag.empty(&mut output);
    Some(output)
}

pub fn put_sheet(sheet: Element, output: &mut Vec<u8>) {
    let Some(node) = sheet.child("sheetProtection") else {
        return;
    };
    let mut flags = Vec::new();
    flags.put_u32(u32::from(node.flag("sheet", false)));
    for (name, default) in LOCKS {
        flags.put_u32(u32::from(!node.flag(name, default)));
    }
    let hash = Hash::of(node, PLAIN);
    if let Some(hash) = &hash {
        let mut data = Vec::new();
        data.put_u32(hash.spins);
        data.put(&flags);
        hash.put(&mut data);
        put(output, ids::SHEET_PROTECTION_ISO, &data);
    }
    let mut data = Vec::new();
    data.put_u16(if hash.is_some() {
        0
    } else {
        short(node, "password")
    });
    data.put(&flags);
    put(output, ids::SHEET_PROTECTION, &data);
}

/// Защита листа диаграммы: только содержимое и объекты.
pub fn read_chart(mut input: Bytes, hash: Option<Hash>) -> Option<String> {
    let password = input.u16()?;
    let (content, objects) = (input.u32()? != 0, input.u32()? != 0);
    let mut tag = verifier(Tag::new("sheetProtection"), "password", password);
    if let Some(hash) = hash {
        tag = hash.write(tag, PLAIN);
    }
    let mut output = String::new();
    tag.on("content", content)
        .on("objects", objects)
        .empty(&mut output);
    Some(output)
}

pub fn read_chart_hash(mut input: Bytes) -> Option<Hash> {
    let spins = input.u32()?;
    input.skip(8)?;
    Hash::read(&mut input, spins)
}

pub fn put_chart(sheet: Element, output: &mut Vec<u8>) {
    let Some(node) = sheet.child("sheetProtection") else {
        return;
    };
    let mut flags = Vec::new();
    for name in ["content", "objects"] {
        flags.put_u32(u32::from(node.flag(name, false)));
    }
    let hash = Hash::of(node, PLAIN);
    if let Some(hash) = &hash {
        let mut data = Vec::new();
        data.put_u32(hash.spins);
        data.put(&flags);
        hash.put(&mut data);
        put(output, ids::CHART_SHEET_PROTECTION_ISO, &data);
    }
    let mut data = Vec::new();
    data.put_u16(if hash.is_some() {
        0
    } else {
        short(node, "password")
    });
    data.put(&flags);
    put(output, ids::CHART_SHEET_PROTECTION, &data);
}

pub fn read_range_hash(mut input: Bytes) -> Option<Hash> {
    let spins = input.u32()?;
    input.ranges()?;
    input.string()?;
    let size = input.u32()?;
    input.skip(size as usize)?;
    Hash::read(&mut input, spins)
}

/// Область, которую можно править на защищённом листе. Список людей с
/// доступом записан языком Windows и не переносится.
pub fn read_range(mut input: Bytes, hash: Option<Hash>, output: &mut String) -> Option<()> {
    let password = input.u16()?;
    let areas = input.ranges()?;
    let name = input.string()?;
    let mut tag = verifier(Tag::new("protectedRange"), "password", password);
    if let Some(hash) = hash {
        tag = hash.write(tag, PLAIN);
    }
    tag.with("sqref", sqref(&areas))
        .text("name", &name)
        .empty(output);
    Some(())
}

pub fn put_ranges(sheet: Element, output: &mut Vec<u8>) {
    let Some(list) = sheet.child("protectedRanges") else {
        return;
    };
    for node in list.all("protectedRange") {
        let mut place = Vec::new();
        place.put_ranges(&ranges(node, "sqref"));
        place.put_string(&node.attribute("name").unwrap_or_default());
        place.put_u32(0);
        let hash = Hash::of(node, PLAIN);
        if let Some(hash) = &hash {
            let mut data = Vec::new();
            data.put_u32(hash.spins);
            data.put(&place);
            hash.put(&mut data);
            put(output, ids::RANGE_PROTECTION_ISO, &data);
        }
        let mut data = Vec::new();
        data.put_u16(if hash.is_some() {
            0
        } else {
            short(node, "password")
        });
        data.put(&place);
        put(output, ids::RANGE_PROTECTION, &data);
    }
}

pub fn read_book_hash(mut input: Bytes) -> Option<[Hash; 2]> {
    let (book, revisions) = (input.u32()?, input.u32()?);
    input.skip(2)?;
    let book = Hash::read(&mut input, book)?;
    Some([book, Hash::read(&mut input, revisions).unwrap_or_default()])
}

pub fn read_book(mut input: Bytes, hashes: Option<[Hash; 2]>) -> Option<String> {
    let (book, revisions) = (input.u16()?, input.u16()?);
    let flags = input.u16()?;
    let tag = verifier(Tag::new("workbookProtection"), "workbookPassword", book);
    let mut tag = verifier(tag, "revisionsPassword", revisions);
    if let Some([book, revisions]) = hashes {
        tag = revisions.write(book.write(tag, BOOK), REVISIONS);
    }
    let mut output = String::new();
    tag.on("lockStructure", flags & 1 != 0)
        .on("lockWindows", flags & 2 != 0)
        .on("lockRevision", flags & 4 != 0)
        .empty(&mut output);
    Some(output)
}

pub fn put_book(book: Element, output: &mut Vec<u8>) {
    let Some(node) = book.child("workbookProtection") else {
        return;
    };
    let flags = ["lockStructure", "lockWindows", "lockRevision"];
    let flags = bits(&flags.map(|name| node.flag(name, false))) as u16;
    let hashes = [Hash::of(node, BOOK), Hash::of(node, REVISIONS)];
    let has_hash = hashes.iter().any(Option::is_some);
    if has_hash {
        let hashes = hashes.map(Option::unwrap_or_default);
        let mut data = Vec::new();
        data.put_u32(hashes[0].spins);
        data.put_u32(hashes[1].spins);
        data.put_u16(flags);
        for hash in &hashes {
            hash.put(&mut data);
        }
        put(output, ids::BOOK_PROTECTION_ISO, &data);
    }
    let mut data = Vec::new();
    for name in ["workbookPassword", "revisionsPassword"] {
        data.put_u16(if has_hash { 0 } else { short(node, name) });
    }
    data.put_u16(flags);
    put(output, ids::BOOK_PROTECTION, &data);
}
