//! Документы OOXML в варианте ISO Strict. От обычного (Transitional) они
//! отличаются адресами пространств имён и записью части значений: проценты со
//! знаком, длины с единицами, начало и конец строки вместо левого и правого
//! края.
//!
//! Пакет переводит такой файл в обычный, и редакторы видят один вариант.

mod address;
mod part;
mod words;

use ro_opc::{OpcError, Package};

const RELATION: &str = "http://purl.oclc.org/ooxml/officeDocument/relationships/officeDocument";

/// Записан ли документ в варианте Strict.
pub fn is_strict(package: &Package) -> Result<bool, OpcError> {
    let relations = package.relationships("")?;
    Ok(relations.iter().any(|relation| relation.kind == RELATION))
}

/// Тот же документ в обычном варианте.
pub fn relaxed(package: &Package) -> Result<Vec<u8>, OpcError> {
    let mut package = package.clone();
    let names: Vec<String> = package.part_names().map(str::to_owned).collect();
    for name in names {
        let lower = name.to_ascii_lowercase();
        if lower.ends_with(".xml") || lower.ends_with(".rels") {
            let patch = part::relaxed(&package.xml(&name)?);
            package.patch(&name, patch)?;
        }
    }
    package.to_bytes()
}
