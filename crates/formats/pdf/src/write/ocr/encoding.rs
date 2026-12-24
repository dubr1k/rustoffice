//! Однобайтовые коды невидимого OCR и их соответствие Unicode.

use std::collections::{BTreeMap, btree_map::Entry};

use crate::syntax::{Entries, Update};

/// В WinAnsi 0x20 — пробел, а 0xA0 тоже может читаться как пробел.
/// Печатный ASCII оставляем как есть, остальные буквы занимают 0xA1…0xFF.
const FIRST: usize = 0xA1;
const SLOTS: usize = 256 - FIRST;

#[derive(Clone, Copy)]
pub(super) struct Code {
    pub font: usize,
    pub byte: u8,
}

#[derive(Default)]
pub(super) struct Alphabet {
    pub codes: BTreeMap<char, Code>,
    pub fonts: Vec<Font>,
}

impl Alphabet {
    pub fn new(symbols: impl Iterator<Item = char>) -> Self {
        let mut alphabet = Self::default();
        let mut extended = 0;
        for symbol in symbols {
            let Entry::Vacant(slot) = alphabet.codes.entry(symbol) else {
                continue;
            };
            let code = if symbol.is_ascii() {
                Code {
                    font: 0,
                    byte: symbol as u8,
                }
            } else {
                let font = extended / SLOTS;
                let byte = (FIRST + extended % SLOTS) as u8;
                extended += 1;
                Code { font, byte }
            };
            if code.font == alphabet.fonts.len() {
                alphabet.fonts.push(Font::default());
            }
            alphabet.fonts[code.font].table.push((code.byte, symbol));
            slot.insert(code);
        }
        alphabet
    }
}

#[derive(Default)]
pub(super) struct Font {
    table: Vec<(u8, char)>,
}

impl Font {
    /// После удаления порядок появления символов в исходнике не сохраняем.
    pub fn remaining(codes: BTreeMap<u8, char>) -> Self {
        Self {
            table: codes.into_iter().collect(),
        }
    }

    /// Courier входит в стандартные шрифты PDF. Ширина всех знаков равна
    /// 600 единицам. Режим 3 Tr скрывает глифы, а ToUnicode задаёт текст.
    pub fn mapping(&self, name: &str) -> String {
        let mut map = format!(
            "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n\
             /CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n\
             /CMapName /{name}UCS def\n/CMapType 2 def\n\
             1 begincodespacerange\n<00> <FF>\nendcodespacerange\n"
        );
        // Один блок соответствий вмещает не больше ста строк.
        for group in self.table.chunks(100) {
            map.push_str(&format!("{} beginbfchar\n", group.len()));
            for (byte, symbol) in group {
                let mut units = [0; 2];
                let units: String = symbol
                    .encode_utf16(&mut units)
                    .iter()
                    .map(|unit| format!("{unit:04X}"))
                    .collect();
                map.push_str(&format!("<{byte:02X}> <{units}>\n"));
            }
            map.push_str("endbfchar\n");
        }
        map.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");
        map
    }

    pub fn write(&self, name: &str, update: &mut Update) -> String {
        let map = self.mapping(name);
        let mut entries = Entries::default();
        entries.set("Type", "/Font");
        entries.set("Subtype", "/Type1");
        entries.set("BaseFont", "/Courier");
        entries.set("Encoding", "/WinAnsiEncoding");
        entries.set(
            "ToUnicode",
            update.add_stream(Entries::default(), map.as_bytes()),
        );
        update.add(entries.to_bytes())
    }
}
