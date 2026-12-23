//! Поля: в тексте от них знаки начала, разделителя и конца, а отдельный
//! перечень говорит, где они стоят и какого вида.

use ro_codecs::bytes::Put;

use super::plc;
use crate::fib::Part;

pub const BEGIN: u16 = 0x13;
pub const SEPARATOR: u16 = 0x14;
pub const END: u16 = 0x15;

/// Виды полей по первому слову кода.
const KINDS: [(&str, u8); 63] = [
    ("REF", 0x03),
    ("FTNREF", 0x05),
    ("SET", 0x06),
    ("IF", 0x07),
    ("INDEX", 0x08),
    ("STYLEREF", 0x0A),
    ("SEQ", 0x0C),
    ("TOC", 0x0D),
    ("INFO", 0x0E),
    ("TITLE", 0x0F),
    ("SUBJECT", 0x10),
    ("AUTHOR", 0x11),
    ("KEYWORDS", 0x12),
    ("COMMENTS", 0x13),
    ("LASTSAVEDBY", 0x14),
    ("CREATEDATE", 0x15),
    ("SAVEDATE", 0x16),
    ("PRINTDATE", 0x17),
    ("REVNUM", 0x18),
    ("EDITTIME", 0x19),
    ("NUMPAGES", 0x1A),
    ("NUMWORDS", 0x1B),
    ("NUMCHARS", 0x1C),
    ("FILENAME", 0x1D),
    ("TEMPLATE", 0x1E),
    ("DATE", 0x1F),
    ("TIME", 0x20),
    ("PAGE", 0x21),
    ("QUOTE", 0x23),
    ("PAGEREF", 0x25),
    ("ASK", 0x26),
    ("FILLIN", 0x27),
    ("NEXT", 0x29),
    ("NEXTIF", 0x2A),
    ("SKIPIF", 0x2B),
    ("MERGEREC", 0x2C),
    ("PRINT", 0x30),
    ("EQ", 0x31),
    ("GOTOBUTTON", 0x32),
    ("AUTONUMOUT", 0x34),
    ("AUTONUMLGL", 0x35),
    ("AUTONUM", 0x36),
    ("SYMBOL", 0x39),
    ("MERGEFIELD", 0x3B),
    ("USERNAME", 0x3C),
    ("USERINITIALS", 0x3D),
    ("USERADDRESS", 0x3E),
    ("BARCODE", 0x3F),
    ("DOCVARIABLE", 0x40),
    ("SECTION", 0x41),
    ("SECTIONPAGES", 0x42),
    ("FILESIZE", 0x45),
    ("FORMTEXT", 0x46),
    ("FORMCHECKBOX", 0x47),
    ("NOTEREF", 0x48),
    ("TOA", 0x49),
    ("MERGESEQ", 0x4B),
    ("AUTOTEXT", 0x4F),
    ("COMPARE", 0x50),
    ("FORMDROPDOWN", 0x53),
    ("ADVANCE", 0x54),
    ("DOCPROPERTY", 0x55),
    ("HYPERLINK", 0x58),
];

/// Поля, которые в перечень не входят: Word находит их по тексту.
const HIDDEN: [&str; 5] = ["XE", "TC", "RD", "TA", "PRIVATE"];

fn kind(code: &str) -> Option<u8> {
    let name = code.split_whitespace().next().unwrap_or_default();
    let is = |known: &str| known.eq_ignore_ascii_case(name);
    if HIDDEN.into_iter().any(is) {
        return None;
    }
    if name.starts_with('=') {
        return Some(0x22);
    }
    let known = KINDS.iter().find(|(known, _)| is(known));
    // Единица — поле, которое программа не разобрала.
    Some(known.map_or(1, |(_, kind)| *kind))
}

/// Знаки полей каждой части документа.
#[derive(Debug, Default)]
pub struct Fields {
    parts: [Vec<(u32, [u8; 2])>; 7],
    /// Входит ли открытое поле в перечень.
    open: Vec<bool>,
}

impl Fields {
    pub fn begin(&mut self, part: Part, at: u32, code: &str) {
        let kind = kind(code);
        self.open.push(kind.is_some());
        if let Some(kind) = kind {
            self.parts[part as usize].push((at, [BEGIN as u8, kind]));
        }
    }

    pub fn separate(&mut self, part: Part, at: u32) {
        if self.open.last() == Some(&true) {
            self.parts[part as usize].push((at, [SEPARATOR as u8, 0xFF]));
        }
    }

    pub fn end(&mut self, part: Part, at: u32, is_nested: bool) {
        if self.open.pop() == Some(true) {
            // Разделитель у поля есть всегда.
            let flags = 0x80 | u8::from(is_nested) << 6;
            self.parts[part as usize].push((at, [END as u8, flags]));
        }
    }

    /// Перечень одной части. `end` — её длина.
    pub fn table(&self, part: Part, end: u32) -> Vec<u8> {
        let own = &self.parts[part as usize];
        if own.is_empty() {
            return Vec::new();
        }
        let places = own.iter().map(|(at, _)| *at).chain([end]);
        let mut output = plc(places);
        own.iter().for_each(|(_, data)| output.put(data));
        output
    }
}
