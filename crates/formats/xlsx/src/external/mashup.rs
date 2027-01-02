//! Запросы Power Query. Лежат в `customXml` как вложенный пакет в base64
//! (MS-QDEFF): версия, длина, пакет с текстом M, разрешения, сведения о
//! запросах. При чтении текст только разбирается, но не выполняется.

mod write;

use ro_codecs::base64;
use ro_codecs::xml::XmlTree;
use ro_mashup::{Document, syntax};
use ro_opc::Package;
use ro_sheets::Query;

use crate::XlsxError;

pub(crate) use write::{Fill, describe, write};

const MASHUP: &str = "http://schemas.microsoft.com/DataMashup";
const SECTION: &str = "Formulas/Section1.m";
/// Длиннее в одной книге текст запросов не читаем.
const MAX_TEXT: usize = 4 << 20;

/// Часть книги с запросами.
struct Found {
    part: String,
    /// Расшифрованное содержимое целиком.
    data: Vec<u8>,
    section: String,
}

pub(super) fn queries(package: &Package, main: &str) -> Result<Vec<Query>, XlsxError> {
    let mut output = Vec::new();
    for found in all(package, main)? {
        // Повреждённое описание не мешает открыть книгу: оно сохранится как есть.
        let members = syntax::split_section(&found.section).unwrap_or_default();
        output.extend(members.into_iter().map(|own| Query {
            steps: Document::steps(&own.text).unwrap_or_default(),
            name: own.name,
            text: own.text,
            attributes: own.attributes,
        }));
    }
    Ok(output)
}

fn all(package: &Package, main: &str) -> Result<Vec<Found>, XlsxError> {
    let relationships = package.relationships(main)?;
    let items = relationships.iter().filter(|own| own.is_kind("customXml"));
    let mut output = Vec::new();
    for item in items.filter(|own| !own.is_external()) {
        let Ok(bytes) = package.part(&item.target) else {
            continue;
        };
        let text = text(bytes).filter(|text| text.contains(MASHUP));
        output.extend(text.and_then(|text| found(package, &item.target, &text)));
    }
    Ok(output)
}

/// Excel записывает эту часть в UTF-16.
fn text(bytes: &[u8]) -> Option<String> {
    let units = |read: fn([u8; 2]) -> u16| {
        let (pairs, _) = bytes[2..].as_chunks::<2>();
        let units: Vec<u16> = pairs.iter().map(|pair| read(*pair)).collect();
        String::from_utf16(&units).ok()
    };
    match bytes {
        [0xFF, 0xFE, ..] => units(u16::from_le_bytes),
        [0xFE, 0xFF, ..] => units(u16::from_be_bytes),
        _ => String::from_utf8(bytes.to_vec()).ok(),
    }
}

fn found(package: &Package, name: &str, text: &str) -> Option<Found> {
    let text = text.trim_start_matches('\u{feff}');
    let tree = XmlTree::parse(name, text.as_bytes(), package.limits()).ok()?;
    let root = tree.root();
    if !tree.is(root, MASHUP, "DataMashup") {
        return None;
    }
    let encoded: String = tree.text(root).split_whitespace().collect();
    let data = base64::decode(&encoded)?;
    let inner = Package::open(block(&data, 4)?.0.to_vec(), *package.limits()).ok()?;
    let section = inner.part(SECTION).ok()?;
    let section = section.get(..section.len().min(MAX_TEXT))?;
    let section = String::from_utf8_lossy(section).into_owned();
    Some(Found {
        part: name.to_owned(),
        data,
        section,
    })
}

/// Длина и содержимое блока с указанного места, затем место за ним.
fn block(data: &[u8], at: usize) -> Option<(&[u8], usize)> {
    let length = data
        .get(at..at + 4)?
        .try_into()
        .ok()
        .map(u32::from_le_bytes)?;
    let start = at + 4;
    let end = start.checked_add(usize::try_from(length).ok()?)?;
    Some((data.get(start..end)?, end))
}
