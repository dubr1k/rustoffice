//! Метаданные ячеек. Из них нужен один признак: формула — динамический
//! массив, а не старая формула массива в фигурных скобках.

use ro_codecs::bytes::Put;
use ro_codecs::xml::XmlTree;
use ro_opc::ns;

use crate::XlsbError;
use crate::ids;
use crate::record::{Fields, PutFields, Records, put};
use crate::xml::{Element, HEADER};

const TYPE: &str = "XLDAPR";
const DYNAMIC: &str = "http://schemas.microsoft.com/office/spreadsheetml/2017/dynamicarray";
/// Копирование, вставка, объединение и сдвиг сохраняют признак.
const FLAGS: u32 = 0xD06A_C0B0;
const VERSION: u32 = 120_000;
/// Версия программы, которая ввела динамические массивы.
const INTRODUCED: [u8; 4] = [0x02, 0x02, 0, 0];

/// Для каждого номера метаданных ячейки — динамический ли это массив.
pub fn read(part: &str, data: &[u8]) -> Result<Vec<bool>, XlsbError> {
    let mut types = Vec::new();
    let mut flags = Vec::new();
    let mut cells = Vec::new();
    let (mut is_own, mut is_cell) = (false, false);
    for record in Records::open(part, data)? {
        let mut input = record.data;
        match record.id {
            ids::META_TYPE => {
                let name = input.skip(8).and_then(|()| input.string());
                types.push(name.is_some_and(|name| name == TYPE));
            }
            ids::BEGIN_FUTURE_METAS => {
                let name = input.skip(4).and_then(|()| input.string());
                is_own = name.is_some_and(|name| name == TYPE);
            }
            ids::FUTURE_META_BEGIN if is_own => flags.push(false),
            ids::END_DYNAMIC_ARRAY if is_own => {
                let is_dynamic = input.u16().is_some_and(|value| value & 1 != 0);
                if let Some(flag) = flags.last_mut() {
                    *flag = is_dynamic;
                }
            }
            ids::BEGIN_META_BLOCKS => {
                is_cell = input.skip(4).and_then(|()| input.u32()) == Some(1);
            }
            ids::META_BLOCK if is_cell => {
                let count = input.u32().unwrap_or(0);
                let mut found = false;
                for _ in 0..count {
                    let Some((kind, index)) = input.u32().zip(input.u32()) else {
                        break;
                    };
                    let kind = (kind as usize).checked_sub(1);
                    found |= kind.and_then(|kind| types.get(kind)) == Some(&true)
                        && flags.get(index as usize) == Some(&true);
                }
                cells.push(found);
            }
            _ => {}
        }
    }
    Ok(cells)
}

/// То же из разметки XLSX.
pub fn of(tree: &XmlTree) -> Vec<bool> {
    let metadata = Element::root(tree);
    let list = metadata.child("metadataTypes");
    let types: Vec<bool> = list
        .into_iter()
        .flat_map(|list| list.all("metadataType"))
        .map(|kind| kind.attribute("name").as_deref() == Some(TYPE))
        .collect();
    let flags: Vec<bool> = metadata
        .all("futureMetadata")
        .filter(|store| store.attribute("name").as_deref() == Some(TYPE))
        .flat_map(|store| store.all("bk"))
        .map(|block| {
            let mut inside = tree.descendants_named(block.node, DYNAMIC, "dynamicArrayProperties");
            inside.any(|node| {
                let value = tree.attribute(node, "fDynamic");
                matches!(value.as_deref(), Some("1" | "true"))
            })
        })
        .collect();
    let cells = metadata.child("cellMetadata");
    cells
        .into_iter()
        .flat_map(|list| list.all("bk"))
        .map(|block| {
            block.all("rc").any(|link| {
                let kind = link
                    .number::<usize>("t")
                    .and_then(|kind| kind.checked_sub(1));
                let index = link.number("v").unwrap_or(0_usize);
                kind.and_then(|kind| types.get(kind)) == Some(&true)
                    && flags.get(index) == Some(&true)
            })
        })
        .collect()
}

/// Часть XLSX с единственной записью: её номер — единица.
pub fn write() -> String {
    format!(
        "{HEADER}<metadata xmlns=\"{}\" xmlns:xda=\"{DYNAMIC}\"><metadataTypes count=\"1\">\
         <metadataType name=\"{TYPE}\" minSupportedVersion=\"{VERSION}\" copy=\"1\" pasteAll=\"1\" \
         pasteValues=\"1\" merge=\"1\" splitFirst=\"1\" rowColShift=\"1\" clearFormats=\"1\" \
         clearComments=\"1\" assign=\"1\" coerce=\"1\" cellMeta=\"1\"/></metadataTypes>\
         <futureMetadata name=\"{TYPE}\" count=\"1\"><bk><extLst>\
         <ext uri=\"{{bdbb8cdc-fa1e-496e-a857-3c3f30c029c3}}\">\
         <xda:dynamicArrayProperties fDynamic=\"1\" fCollapsed=\"0\"/></ext></extLst></bk>\
         </futureMetadata><cellMetadata count=\"1\"><bk><rc t=\"1\" v=\"0\"/></bk>\
         </cellMetadata></metadata>",
        ns::SHEET
    )
}

/// Та же запись в двоичном виде.
pub fn data() -> Vec<u8> {
    let mut output = Vec::new();
    let one = 1_u32.to_le_bytes();
    let mut add = |id: u16, data: &[u8]| put(&mut output, id, data);
    add(ids::BEGIN_METADATA, &[]);
    add(ids::BEGIN_META_TYPES, &one);
    let mut kind = Vec::new();
    kind.put_u32(FLAGS);
    kind.put_u32(VERSION);
    kind.put_string(TYPE);
    add(ids::META_TYPE, &kind);
    add(ids::END_META_TYPES, &[]);
    let mut store = one.to_vec();
    store.put_string(TYPE);
    add(ids::BEGIN_FUTURE_METAS, &store);
    add(ids::FUTURE_META_BEGIN, &[]);
    add(ids::FUTURE_BEGIN, &INTRODUCED);
    add(ids::BEGIN_DYNAMIC_ARRAY, &[0; 4]);
    add(ids::END_DYNAMIC_ARRAY, &[1, 0]);
    add(ids::FUTURE_END, &[]);
    add(ids::FUTURE_META_END, &[]);
    add(ids::END_FUTURE_METAS, &[]);
    let mut blocks = Vec::new();
    for value in [1, 1] {
        blocks.put_u32(value);
    }
    add(ids::BEGIN_META_BLOCKS, &blocks);
    let mut block = Vec::new();
    for value in [1, 1, 0] {
        block.put_u32(value);
    }
    add(ids::META_BLOCK, &block);
    add(ids::END_META_BLOCKS, &[]);
    add(ids::END_METADATA, &[]);
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_records_mark_a_dynamic_array() {
        assert_eq!(read("metadata", &data()).unwrap(), [true]);
        let tree = XmlTree::parse(
            "metadata",
            write().as_bytes(),
            &ro_codecs::Limits::default(),
        );
        assert_eq!(of(&tree.unwrap()), [true]);
    }
}
