//! Картинки файла: общее хранилище, на которое фигуры ссылаются номерами.

use std::io::Read;

use flate2::read::ZlibDecoder;
use ro_codecs::bytes::Bytes;
use ro_codecs::raster;

use crate::{Record, Records};

pub(crate) const DGG: u16 = 0xF000;
pub(crate) const LIST: u16 = 0xF001;
pub(crate) const ENTRY: u16 = 0xF007;
pub(crate) const EMF: u16 = 0xF01A;
pub(crate) const WMF: u16 = 0xF01B;
const PICT: u16 = 0xF01C;
pub(crate) const JPEG: u16 = 0xF01D;
pub(crate) const PNG: u16 = 0xF01E;
pub(crate) const DIB: u16 = 0xF01F;
pub(crate) const TIFF: u16 = 0xF029;
const CMYK: u16 = 0xF02A;

/// Распакованный рисунок больше этого не бывает.
const MAX_PICTURE: u64 = 256 << 20;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Blip {
    pub data: Vec<u8>,
    pub extension: &'static str,
}

impl Blip {
    /// Картинка из записи. `None` — вид неизвестен или данные повреждены.
    pub fn read(record: &Record) -> Option<Self> {
        let mut input = record.input();
        // Второй отпечаток есть у записей с нечётным признаком.
        input.skip(if record.instance & 1 == 1 { 32 } else { 16 })?;
        let own = |data: &[u8], extension| {
            Some(Self {
                data: data.to_vec(),
                extension,
            })
        };
        match record.kind {
            EMF | WMF => {
                input.skip(20)?;
                let (width, height) = (input.i32()?, input.i32()?);
                input.skip(4)?;
                let is_packed = input.u8()? == 0;
                input.skip(1)?;
                let data = if is_packed {
                    let mut data = Vec::new();
                    let source = ZlibDecoder::new(input.rest());
                    source.take(MAX_PICTURE).read_to_end(&mut data).ok()?;
                    data
                } else {
                    input.rest().to_vec()
                };
                Some(if record.kind == EMF {
                    Self {
                        data,
                        extension: "emf",
                    }
                } else {
                    // Размер записан в EMU, рамке нужны двадцатые доли пункта.
                    Self {
                        data: raster::placeable(&data, width / 635, height / 635),
                        extension: "wmf",
                    }
                })
            }
            JPEG | CMYK | PNG | TIFF => {
                input.skip(1)?;
                let extension = match record.kind {
                    PNG => "png",
                    TIFF => "tiff",
                    _ => "jpeg",
                };
                own(input.rest(), extension)
            }
            DIB => {
                input.skip(1)?;
                own(&raster::bitmap(input.rest())?, "bmp")
            }
            PICT => None,
            _ => None,
        }
    }
}

/// Хранилище картинок.
#[derive(Debug, Clone, Default)]
pub struct Store {
    blips: Vec<Option<Blip>>,
}

impl Store {
    /// Читает хранилище. `stream` — поток, где лежат сами картинки, если они
    /// записаны отдельно от списка.
    pub fn read(data: &[u8], stream: &[u8]) -> Self {
        let mut store = Self::default();
        for record in Records::new(data) {
            match record.kind {
                DGG => return Self::read(record.data, stream),
                LIST => {
                    let entries = record.children();
                    store.blips = entries.map(|entry| read_entry(&entry, stream)).collect();
                }
                _ => {}
            }
        }
        store
    }

    /// Картинки, записанные подряд, без списка: так они лежат у рисунка в
    /// строке документа Word.
    pub fn loose(data: &[u8]) -> Self {
        let entries = Records::new(data);
        Self {
            blips: entries.map(|entry| read_entry(&entry, &[])).collect(),
        }
    }

    /// Картинка по номеру с единицы.
    pub fn get(&self, number: u32) -> Option<&Blip> {
        let index = (number as usize).checked_sub(1)?;
        self.blips.get(index)?.as_ref()
    }
}

fn read_entry(entry: &Record, stream: &[u8]) -> Option<Blip> {
    if entry.kind != ENTRY {
        return Blip::read(entry);
    }
    let mut input: Bytes = entry.input();
    input.skip(20)?;
    let size = input.u32()?;
    input.skip(4)?;
    let offset = input.u32()?;
    input.skip(1)?;
    let name = input.u8()?;
    input.skip(2)?;
    input.skip(usize::from(name))?;
    if let Some(record) = Records::new(input.rest()).next() {
        return Blip::read(&record);
    }
    if size == 0 || offset == u32::MAX {
        return None;
    }
    let record = Records::new(stream.get(offset as usize..)?).next()?;
    Blip::read(&record)
}
