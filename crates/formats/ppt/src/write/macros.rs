//! Проект VBA: сжатый составной файл отдельным объектом и ссылка на него.

use std::io::Write;

use flate2::Compression;
use flate2::write::ZlibEncoder;
use ro_codecs::Limits;
use ro_codecs::bytes::Put;
use ro_macros::Project;
use ro_odraw::write::container;

use super::records::{atom, versioned};
use crate::PptError;
use crate::ids;

/// Объект с проектом.
pub fn storage(project: &Project, limits: &Limits) -> Result<Vec<u8>, PptError> {
    let bytes = ro_vba::to_bytes(project, limits).map_err(|_| PptError::Macros)?;
    let mut data = Vec::new();
    data.put_u32(u32::try_from(bytes.len()).map_err(|_| PptError::TooLarge)?);
    let mut packer = ZlibEncoder::new(data, Compression::default());
    let packed = packer.write_all(&bytes).and_then(|()| packer.finish());
    let packed = packed.map_err(|_| PptError::Macros)?;
    Ok(atom(ids::STORAGE, 1, &packed))
}

/// Сведения о проекте в описании презентации.
pub fn info(object: u32) -> Vec<u8> {
    let mut data = Vec::new();
    data.put_u32(object);
    // В проекте есть код, версия среды постоянна.
    data.put_u32(1);
    data.put_u32(2);
    let own = versioned(2, ids::VBA_ATOM, 0, &data);
    container(ids::LIST, 0, &container(ids::VBA, 1, &own))
}
