//! Проект VBA: составной файл внутри записи, обычно сжатый.

use std::io::Read;

use flate2::read::ZlibDecoder;
use ro_codecs::Limits;
use ro_macros::Project;
use ro_odraw::Record;

/// Распакованный проект больше этого не бывает.
const MAX_PROJECT: u64 = 256 << 20;

pub fn read(record: &Record) -> Project {
    let limits = Limits::default();
    if record.instance == 0 {
        return ro_vba::from_bytes(record.data, &limits);
    }
    // Перед сжатыми данными записан размер без сжатия.
    let packed = record.data.get(4..).unwrap_or_default();
    let mut bytes = Vec::new();
    let source = ZlibDecoder::new(packed);
    match source.take(MAX_PROJECT).read_to_end(&mut bytes) {
        Ok(_) => ro_vba::from_bytes(&bytes, &limits),
        Err(_) => Project::damaged(record.data.into()),
    }
}
