use std::io::{Cursor, Write};
use std::sync::Arc;

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, DateTime, System, ZipArchive, ZipWriter};

use crate::OpcError;
use crate::package::{Change, Package};
use crate::read::{Names, container};

/// Дата и система записей одинаковы во всех сборках: файл не раскрывает время
/// правки, а те же данные дают те же байты в Windows, macOS и Linux. Без явной
/// системы библиотека пишет DOS в Windows и Unix в остальных ОС.
fn options() -> SimpleFileOptions {
    SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .last_modified_time(DateTime::default())
        .system(System::Unix)
}

pub(crate) fn save(package: &Package) -> Result<Vec<u8>, OpcError> {
    if package.changed.is_empty() {
        return Ok(package.original.to_vec());
    }
    let mut archive =
        ZipArchive::new(Cursor::new(Arc::clone(&package.original))).map_err(container)?;
    let names = Names::of(&archive);
    let mut writer = ZipWriter::new(Cursor::new(Vec::with_capacity(package.original.len())));
    for index in 0..archive.len() {
        let entry = archive.by_index_raw(index).map_err(container)?;
        let own = entry.name().map_err(container)?.into_owned();
        let name = names.plain(&own);
        match package.changed.get(&name) {
            None if name == own => writer.raw_copy_file(entry).map_err(container)?,
            None => writer
                .raw_copy_file_rename(entry, name.as_str())
                .map_err(container)?,
            Some(Change::Removed) => {}
            Some(Change::Replaced | Change::Added) => {
                drop(entry);
                write_part(&mut writer, &name, package.part(&name)?)?;
            }
        }
    }
    for (name, change) in &package.changed {
        if *change == Change::Added {
            write_part(&mut writer, name, package.part(name)?)?;
        }
    }
    Ok(writer.finish().map_err(container)?.into_inner())
}

/// Собирает архив из частей в заданном порядке.
pub fn build(parts: impl IntoIterator<Item = (String, Vec<u8>)>) -> Result<Vec<u8>, OpcError> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in parts {
        write_part(&mut writer, &name, &data)?;
    }
    Ok(writer.finish().map_err(container)?.into_inner())
}

fn write_part(
    writer: &mut ZipWriter<Cursor<Vec<u8>>>,
    name: &str,
    data: &[u8],
) -> Result<(), OpcError> {
    // OpenDocument узнают по первой из этих частей, а iWork читает свои
    // прямо из файла, поэтому они лежат без сжатия.
    let is_plain = name == "mimetype" || name.ends_with(".iwa") || name.ends_with("Index.zip");
    let method = match is_plain {
        true => CompressionMethod::Stored,
        false => CompressionMethod::Deflated,
    };
    let options = options().compression_method(method);
    writer.start_file(name, options).map_err(container)?;
    writer.write_all(data).map_err(container)
}
