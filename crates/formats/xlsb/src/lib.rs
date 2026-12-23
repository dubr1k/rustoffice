//! Двоичные книги Excel (XLSB).
//!
//! Файл переводится по частям в XLSX и обратно. Рисунки, диаграммы, тема и
//! проект VBA одинаковы в обоих форматах и копируются без изменений.

mod check;
mod color;
mod comments;
mod context;
mod differential;
mod error;
mod filter;
mod font;
mod ids;
mod look;
mod lost;
mod metadata;
mod outer;
mod outside;
mod page;
mod paint;
mod parts;
mod protection;
mod read;
mod record;
mod registry;
mod rich;
mod rules;
mod strings;
mod styles;
mod table;
mod validation;
mod view;
mod workbook;
mod write;
mod xml;

use ro_calc::Environment;
use ro_i18n::Phrase;
use ro_opc::{OpcError, Package};

pub use error::XlsbError;

const MAIN: &str = "application/vnd.ms-excel.sheet.binary.macroEnabled.main";

/// Двоичная ли это книга. Решает тип главной части, а не имя файла.
pub fn is_xlsb(package: &Package) -> Result<bool, OpcError> {
    let kind = package.content_type(&package.main_part()?)?;
    Ok(kind.is_some_and(|kind| kind.eq_ignore_ascii_case(MAIN)))
}

/// Та же книга в формате XLSX и перечень того, что не перенесено.
pub fn to_xlsx(package: &Package) -> Result<(Vec<u8>, Vec<Phrase>), XlsbError> {
    if !is_xlsb(package)? {
        return Err(XlsbError::NotXlsb);
    }
    let mut lost = lost::Lost::default();
    let bytes = read::package::convert(package, &mut lost)?;
    Ok((bytes, lost.phrases()))
}

/// Книга XLSX в двоичном формате. Готовый файл читается заново и сверяется с
/// исходным.
pub fn from_xlsx(
    package: &Package,
    environment: &Environment,
) -> Result<(Vec<u8>, Vec<Phrase>), XlsbError> {
    let mut lost = lost::Lost::default();
    let bytes = write::package::convert(package, &mut lost)?;
    let written = Package::open(bytes.clone(), *package.limits())?;
    let (copy, _) = to_xlsx(&written)?;
    let source = package.to_bytes()?;
    if !check::is_same(&source, copy, &lost, package.limits(), environment)? {
        return Err(XlsbError::Unverified);
    }
    Ok((bytes, lost.phrases()))
}
