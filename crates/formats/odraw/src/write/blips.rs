//! Хранилище картинок.

use std::collections::HashMap;
use std::io::{Cursor, Write};

use flate2::Compression;
use flate2::write::ZlibEncoder;
use image::ImageFormat;
use ro_codecs::bytes::{Bytes, Put};
use ro_codecs::raster;

use super::{container, put};
use crate::store::{DIB, EMF, ENTRY, JPEG, LIST, PNG, TIFF, WMF};

/// Метка картинки, которая ни на что не указывает.
const TAG: u8 = 0xFF;
/// Заголовок файла BMP и рамка WMF: внутри документа их нет.
const BITMAP_HEAD: usize = 14;
const FRAME: usize = 22;

struct Blip {
    /// Вид в списке картинок.
    kind: u8,
    id: [u8; 16],
    /// Готовая запись вместе с заголовком.
    record: Vec<u8>,
    uses: u32,
}

/// Картинки документа. Одинаковые хранятся один раз.
#[derive(Default)]
pub struct Blips {
    list: Vec<Blip>,
    known: HashMap<[u8; 16], u32>,
}

/// Отпечаток данных: по нему Office узнаёт одинаковые картинки. Защитой он не
/// служит, поэтому хватает FNV-1a.
fn fingerprint(data: &[u8]) -> [u8; 16] {
    let start = 0x6C62_272E_07BB_0142_62B8_2175_6295_C58D_u128;
    let step = 0x0100_0000_0000_0000_013B_u128;
    let hash = data.iter().fold(start, |hash, byte| {
        (hash ^ u128::from(*byte)).wrapping_mul(step)
    });
    hash.to_le_bytes()
}

/// Рамка метафайла в его единицах и размер в EMU.
fn extent(data: &[u8], is_wide: bool) -> Option<([i32; 4], [i32; 2])> {
    let mut input = Bytes::new(data);
    if is_wide {
        // Рамка EMF записана в точках и в сотых долях миллиметра.
        input.skip(8)?;
        let mut next = || Some([input.i32()?, input.i32()?, input.i32()?, input.i32()?]);
        let (bounds, frame) = (next()?, next()?);
        let side = |from: i32, to: i32| to.saturating_sub(from).max(1).saturating_mul(360);
        return Some((bounds, [side(frame[0], frame[2]), side(frame[1], frame[3])]));
    }
    input.skip(6)?;
    let mut next = || input.i16().map(i32::from);
    let bounds = [next()?, next()?, next()?, next()?];
    let units = next()?.max(1);
    let side = |from: i32, to: i32| {
        let size = (i64::from(to) - i64::from(from)).abs().max(1);
        (size * 914_400 / i64::from(units)).min(i64::from(i32::MAX)) as i32
    };
    Some((
        bounds,
        [side(bounds[0], bounds[2]), side(bounds[1], bounds[3])],
    ))
}

fn metafile(data: &[u8], is_wide: bool) -> Option<Vec<u8>> {
    let (bounds, size) = extent(data, is_wide)?;
    let body = if is_wide { data } else { data.get(FRAME..)? };
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(body).ok()?;
    let packed = encoder.finish().ok()?;
    let mut output = Vec::new();
    output.put_u32(body.len() as u32);
    bounds
        .iter()
        .chain(&size)
        .for_each(|own| output.put_i32(*own));
    output.put_u32(packed.len() as u32);
    // Сжато, фильтра нет.
    output.put(&[0, 0xFE]);
    output.put(&packed);
    Some(output)
}

fn plain(data: &[u8]) -> Vec<u8> {
    let mut output = vec![TAG];
    output.put(data);
    output
}

/// Картинка, которую двоичный формат не хранит, переводится в PNG.
fn converted(data: &[u8]) -> Option<Vec<u8>> {
    let picture = image::load_from_memory(data).ok()?;
    let mut output = Cursor::new(Vec::new());
    picture.write_to(&mut output, ImageFormat::Png).ok()?;
    Some(output.into_inner())
}

/// Номер записи, её признак, вид в списке и данные.
fn encoded(data: &[u8]) -> Option<(u16, u16, u8, Vec<u8>)> {
    Some(match raster::sniff(data) {
        Some("png") => (PNG, 0x6E0, 6, plain(data)),
        Some("jpeg") => (JPEG, 0x46A, 5, plain(data)),
        Some("tiff") => (TIFF, 0x6E4, 0x11, plain(data)),
        Some("bmp") => (DIB, 0x7A8, 7, plain(data.get(BITMAP_HEAD..)?)),
        Some("emf") => (EMF, 0x3D4, 2, metafile(data, true)?),
        Some("wmf") => (
            WMF,
            0x216,
            3,
            metafile(&raster::placeable(data, 1440, 1440), false)?,
        ),
        _ => (PNG, 0x6E0, 6, plain(&converted(data)?)),
    })
}

impl Blips {
    /// Номер картинки с единицы. `None` — её вид неизвестен.
    pub fn add(&mut self, data: &[u8]) -> Option<u32> {
        let id = fingerprint(data);
        if let Some(number) = self.known.get(&id) {
            let index = *number as usize - 1;
            self.list[index].uses += 1;
            return Some(*number);
        }
        let (record, instance, kind, body) = encoded(data)?;
        let mut content = id.to_vec();
        content.put(&body);
        let mut output = Vec::new();
        put(&mut output, (0, instance, record), &content);
        self.list.push(Blip {
            kind,
            id,
            record: output,
            uses: 1,
        });
        let number = self.list.len() as u32;
        self.known.insert(id, number);
        Some(number)
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// Описание картинки в списке. `place` — где лежит сама запись, если не
    /// здесь же.
    fn entry(blip: &Blip, place: Option<usize>) -> Vec<u8> {
        let mut data = Vec::new();
        // На Mac метафайлы хранятся рисунками PICT.
        let mac = if matches!(blip.kind, 2 | 3) {
            4
        } else {
            blip.kind
        };
        data.put(&[blip.kind, mac]);
        data.put(&blip.id);
        data.put_u16(u16::from(TAG));
        data.put_u32(blip.record.len() as u32);
        data.put_u32(blip.uses);
        data.put_u32(place.unwrap_or(0) as u32);
        data.put(&[0; 4]);
        if place.is_none() {
            data.put(&blip.record);
        }
        let mut output = Vec::new();
        put(&mut output, (2, u16::from(blip.kind), ENTRY), &data);
        output
    }

    /// Список с картинками внутри.
    pub fn list(&self) -> Vec<u8> {
        let entries: Vec<u8> = self
            .list
            .iter()
            .flat_map(|own| Self::entry(own, None))
            .collect();
        container(LIST, self.list.len() as u16, &entries)
    }

    /// Список, а сами картинки дописываются в отдельный поток.
    pub fn apart(&self, stream: &mut Vec<u8>) -> Vec<u8> {
        let mut entries = Vec::new();
        for own in &self.list {
            entries.put(&Self::entry(own, Some(stream.len())));
            stream.put(&own.record);
        }
        container(LIST, self.list.len() as u16, &entries)
    }

    /// Описание одной картинки вместе с ней: так она лежит у рисунка в строке
    /// документа Word.
    pub fn single(&self, number: u32) -> Option<Vec<u8>> {
        let own = self.list.get((number as usize).checked_sub(1)?)?;
        Some(Self::entry(own, None))
    }
}
