//! Рисунки, которые старые форматы хранят без заголовка файла.

/// Метафайл WMF с рамкой, по которой видны его размеры. Длины — в двадцатых
/// долях пункта. Файл, у которого рамка уже есть, не меняется.
pub fn placeable(data: &[u8], width: i32, height: i32) -> Vec<u8> {
    const KEY: [u8; 4] = [0xD7, 0xCD, 0xC6, 0x9A];
    if data.starts_with(&KEY) {
        return data.to_vec();
    }
    let side = |value: i32| value.clamp(1, i32::from(i16::MAX)) as u16;
    let mut words = [
        0xCDD7_u16,
        0x9AC6,
        0,
        0,
        0,
        side(width),
        side(height),
        1440,
        0,
        0,
        0,
    ];
    words[10] = words[..10].iter().fold(0, |sum, word| sum ^ word);
    let mut output: Vec<u8> = words.iter().flat_map(|word| word.to_le_bytes()).collect();
    output.extend_from_slice(data);
    output
}

/// Файл BMP из растра без заголовка. `None` — растр повреждён.
pub fn bitmap(data: &[u8]) -> Option<Vec<u8>> {
    let word = |at: usize| Some(u16::from_le_bytes(data.get(at..at + 2)?.try_into().ok()?));
    let long = |at: usize| Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?));
    let header = long(0)?;
    let (bits, used, color) = match header {
        12 => (word(10)?, 0, 3),
        40.. => (word(14)?, long(32)?, 4),
        _ => return None,
    };
    let colors = match (used, bits) {
        (0, 1 | 4 | 8) => 1 << bits,
        (used, _) => used.min(256),
    };
    // Маски цветов стоят после заголовка только у самой старой записи.
    let masks = if header == 40 && long(16)? == 3 {
        12
    } else {
        0
    };
    let start = 14 + header.checked_add(masks + colors * color)?;
    let size = u32::try_from(data.len()).ok()?.checked_add(14)?;
    if start > size {
        return None;
    }
    let mut output = b"BM".to_vec();
    for value in [size, 0, start] {
        output.extend(value.to_le_bytes());
    }
    output.extend_from_slice(data);
    Some(output)
}

/// Ширина и высота в точках из заголовка PNG, JPEG, GIF или BMP.
pub fn pixels(data: &[u8]) -> Option<(u32, u32)> {
    let wide = |at: usize| Some(u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?));
    let long = |at: usize| Some(i32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?));
    let word = |at: usize| {
        Some(u32::from(u16::from_le_bytes([
            *data.get(at)?,
            *data.get(at + 1)?,
        ])))
    };
    let size = if data.starts_with(b"\x89PNG") {
        (wide(16)?, wide(20)?)
    } else if data.starts_with(b"GIF8") {
        (word(6)?, word(8)?)
    } else if data.starts_with(b"BM") {
        (long(18)?.unsigned_abs(), long(22)?.unsigned_abs())
    } else {
        jpeg(data)?
    };
    (size.0 > 0 && size.1 > 0).then_some(size)
}

/// Размер стоит в первом описании кадра, до него бывают другие участки.
fn jpeg(data: &[u8]) -> Option<(u32, u32)> {
    let mut rest = data.strip_prefix(b"\xFF\xD8")?;
    loop {
        let [255, kind, high, low, ..] = *rest else {
            return None;
        };
        if kind == 255 {
            rest = &rest[1..];
            continue;
        }
        if matches!(kind, 0xC0..=0xCF) && !matches!(kind, 0xC4 | 0xC8 | 0xCC) {
            let pair = |at: usize| {
                Some(u32::from(u16::from_be_bytes([
                    *rest.get(at)?,
                    *rest.get(at + 1)?,
                ])))
            };
            return Some((pair(7)?, pair(5)?));
        }
        rest = rest.get(2 + usize::from(u16::from_be_bytes([high, low]))..)?;
    }
}

/// Вид изображения по первым байтам. `None` — такой не вставляется.
pub fn sniff(data: &[u8]) -> Option<&'static str> {
    const KNOWN: [(&[u8], &str); 9] = [
        (b"\x89PNG", "png"),
        (b"\xFF\xD8\xFF", "jpeg"),
        (b"GIF8", "gif"),
        (b"BM", "bmp"),
        (b"II*\0", "tiff"),
        (b"MM\0*", "tiff"),
        (b"\xD7\xCD\xC6\x9A", "wmf"),
        (b"\x01\0\x09\0", "wmf"),
        (b"\x01\0\0\0", "emf"),
    ];
    let mut known = KNOWN.iter();
    let (_, name) = known.find(|(mark, _)| data.starts_with(mark))?;
    // У EMF подпись « EMF» стоит дальше, а начало слишком обычное.
    let is_right = *name != "emf" || data.get(40..44) == Some(b" EMF");
    is_right.then_some(*name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_metafile_gets_its_frame_once() {
        let framed = placeable(&[1, 0, 9, 0], 1440, 720);
        assert_eq!(framed.len(), 26);
        let words = framed[..22].chunks(2);
        let sum = words.fold(0, |sum, word| sum ^ u16::from_le_bytes([word[0], word[1]]));
        assert_eq!(sum, 0);
        assert_eq!(placeable(&framed, 1, 1), framed);
    }

    #[test]
    fn sizes_are_in_the_headers() {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend([0, 0, 0, 3, 0, 0, 0, 2]);
        assert_eq!(pixels(&png), Some((3, 2)));
        let jpeg = b"\xFF\xD8\xFF\xE0\0\x04ab\xFF\xC0\0\x11\x08\0\x05\0\x07";
        assert_eq!(pixels(jpeg), Some((7, 5)));
        assert_eq!(pixels(b"\xFF\xD8\xFF\xE0\0"), None);
    }

    #[test]
    fn a_bitmap_finds_its_pixels() {
        let mut data = vec![0; 40 + 16 + 4];
        data[0] = 40;
        data[14] = 4;
        data[32] = 4;
        let file = bitmap(&data).unwrap();
        assert_eq!(&file[..2], b"BM");
        assert_eq!(file[10], 14 + 40 + 16);
        assert_eq!(bitmap(&data[..20]), None);
    }
}
