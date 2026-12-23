//! Звук и видео из файла для вставки на слайд.
//!
//! Запись не распаковывается: проверяется её вид, а из MP4 берутся размер
//! кадра и длительность.

use ro_i18n::Phrase;
use ro_slides::{Media, Recording};

use crate::DocumentError;

/// Вложенность блоков MP4, которую имеет смысл разбирать.
const DEPTH: usize = 6;

/// Определяет вид записи по содержимому, а не по имени файла.
pub fn read_recording(bytes: Vec<u8>) -> Result<Recording, DocumentError> {
    let kind = kind(&bytes).ok_or(DocumentError::Unsupported(Phrase::new(
        "вставка этого файла. Подходят MP4, MOV, AVI, WMV, WebM, MP3, M4A, WAV и WMA",
        "inserting this file. MP4, MOV, AVI, WMV, WebM, MP3, M4A, WAV and WMA are supported",
    )))?;
    let mut found = Found::default();
    if kind.is_boxed {
        boxes(&bytes, 0, &mut found);
    }
    // Звук в контейнере MP4 отличается от видео тем, что кадра в нём нет.
    let is_video = kind.is_video && !(kind.is_boxed && found.has_sound && found.size.is_none());
    let extension = match (is_video, kind.extension) {
        (false, "mp4" | "mov") => "m4a",
        (_, extension) => extension,
    };
    Ok(Recording {
        media: Media {
            extension,
            bytes: bytes.into(),
        },
        is_video,
        size: found.size,
        duration: found.duration,
    })
}

struct Kind {
    extension: &'static str,
    is_video: bool,
    /// Состоит из блоков MP4.
    is_boxed: bool,
}

fn kind(bytes: &[u8]) -> Option<Kind> {
    let has = |at: usize, wanted: &[u8]| bytes.get(at..at + wanted.len()) == Some(wanted);
    let plain = |extension, is_video| {
        Some(Kind {
            extension,
            is_video,
            is_boxed: false,
        })
    };
    if has(4, b"ftyp") {
        let extension = match bytes.get(8..12)? {
            b"qt  " => "mov",
            b"M4A " | b"M4B " => "m4a",
            _ => "mp4",
        };
        return Some(Kind {
            extension,
            is_video: extension != "m4a",
            is_boxed: true,
        });
    }
    if has(0, b"RIFF") {
        return match bytes.get(8..12)? {
            b"WAVE" => plain("wav", false),
            b"AVI " => plain("avi", true),
            _ => None,
        };
    }
    // Заголовок ASF у WMV и WMA один. Видео в нём описано отдельным потоком.
    if has(0, &[0x30, 0x26, 0xB2, 0x75, 0x8E, 0x66, 0xCF, 0x11]) {
        const PICTURE: [u8; 8] = [0xC0, 0xEF, 0x19, 0xBC, 0x4D, 0x5B, 0xCF, 0x11];
        let head = &bytes[..bytes.len().min(65_536)];
        let is_video = head.windows(PICTURE.len()).any(|part| part == PICTURE);
        return plain(if is_video { "wmv" } else { "wma" }, is_video);
    }
    if has(0, &[0x1A, 0x45, 0xDF, 0xA3]) {
        return plain("webm", true);
    }
    let is_frame = bytes.len() > 3 && bytes[0] == 0xFF && bytes[1] & 0xE6 == 0xE2;
    match has(0, b"ID3") || is_frame {
        true => plain("mp3", false),
        false => None,
    }
}

#[derive(Default)]
struct Found {
    size: Option<(u32, u32)>,
    duration: Option<u32>,
    has_sound: bool,
}

/// Обходит блоки `moov/trak/tkhd`, `moov/mvhd` и `hdlr`.
fn boxes(bytes: &[u8], depth: usize, found: &mut Found) {
    let mut rest = bytes;
    while rest.len() >= 8 {
        let number = |at: usize| -> Option<u32> {
            let part = rest.get(at..at + 4)?;
            Some(u32::from_be_bytes(part.try_into().ok()?))
        };
        let Some(short) = number(0) else { return };
        let (head, size) = match short {
            0 => (8, rest.len() as u64),
            1 => {
                let (Some(high), Some(low)) = (number(8), number(12)) else {
                    return;
                };
                (16, u64::from(high) << 32 | u64::from(low))
            }
            size => (8, u64::from(size)),
        };
        let size = usize::try_from(size).unwrap_or(usize::MAX).min(rest.len());
        if size < head {
            return;
        }
        let body = &rest[head..size];
        match &rest[4..8] {
            b"moov" | b"trak" | b"mdia" if depth < DEPTH => boxes(body, depth + 1, found),
            b"mvhd" => found.duration = duration(body).or(found.duration),
            b"tkhd" => found.size = frame(body).or(found.size),
            b"hdlr" => found.has_sound |= body.get(8..12) == Some(b"soun".as_slice()),
            _ => {}
        }
        rest = &rest[size..];
    }
}

fn duration(body: &[u8]) -> Option<u32> {
    let number = |at: usize| -> Option<u64> {
        let part = body.get(at..at + 4)?;
        Some(u64::from(u32::from_be_bytes(part.try_into().ok()?)))
    };
    let (scale, length) = match body.first()? {
        1 => (number(20)?, number(24)? << 32 | number(28)?),
        _ => (number(12)?, number(16)?),
    };
    let milliseconds = length.checked_mul(1000)?.checked_div(scale)?;
    u32::try_from(milliseconds).ok().filter(|time| *time > 0)
}

/// Размер кадра из последних восьми байтов заголовка дорожки. У звука он ноль.
fn frame(body: &[u8]) -> Option<(u32, u32)> {
    let tail = body.get(body.len().checked_sub(8)?..)?;
    let side = |at: usize| u32::from(u16::from_be_bytes([tail[at], tail[at + 1]]));
    let size = (side(0), side(4));
    (size.0 > 0 && size.1 > 0).then_some(size)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(name: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut output = ((body.len() + 8) as u32).to_be_bytes().to_vec();
        output.extend_from_slice(name);
        output.extend_from_slice(body);
        output
    }

    fn movie(brand: &[u8; 4], sides: Option<(u16, u16)>) -> Vec<u8> {
        let mut head = vec![0; 100];
        head[12..16].copy_from_slice(&600_u32.to_be_bytes());
        head[16..20].copy_from_slice(&1500_u32.to_be_bytes());
        let track = |sides: (u16, u16), handler: &[u8; 4]| {
            let mut own = vec![0; 84];
            own[76..78].copy_from_slice(&sides.0.to_be_bytes());
            own[80..82].copy_from_slice(&sides.1.to_be_bytes());
            let mut handled = vec![0; 24];
            handled[8..12].copy_from_slice(handler);
            let media = block(b"mdia", &block(b"hdlr", &handled));
            block(b"trak", &[block(b"tkhd", &own), media].concat())
        };
        let mut moov = [block(b"mvhd", &head), track((0, 0), b"soun")].concat();
        if let Some(sides) = sides {
            moov.extend(track(sides, b"vide"));
        }
        [block(b"ftyp", brand), block(b"moov", &moov)].concat()
    }

    #[test]
    fn movie_tells_its_size_and_length() {
        let own = read_recording(movie(b"isom", Some((1280, 720)))).unwrap();
        assert!(own.is_video && own.media.extension == "mp4");
        assert_eq!((own.size, own.duration), (Some((1280, 720)), Some(2500)));
        // Звук в том же контейнере — не видео.
        let own = read_recording(movie(b"isom", None)).unwrap();
        assert!(!own.is_video && own.media.extension == "m4a");
    }

    #[test]
    fn kind_follows_the_content() {
        let kind = |bytes: &[u8]| {
            let own = read_recording(bytes.to_vec()).ok()?;
            Some((own.media.extension, own.is_video))
        };
        assert_eq!(kind(b"RIFF\0\0\0\0WAVEfmt "), Some(("wav", false)));
        assert_eq!(kind(b"RIFF\0\0\0\0AVI LIST"), Some(("avi", true)));
        assert_eq!(kind(b"ID3\x03\0\0\0\0\0\0"), Some(("mp3", false)));
        assert_eq!(kind(&[0xFF, 0xFB, 0x90, 0x64]), Some(("mp3", false)));
        assert_eq!(kind(&[0x1A, 0x45, 0xDF, 0xA3, 0]), Some(("webm", true)));
        for wrong in [&b"MZ\x90\0"[..], b"#!/bin/sh", b"", b"RIFF\0\0\0\0WEBP"] {
            assert_eq!(kind(wrong), None);
        }
        // Испорченный контейнер не вызывает сбоя и бесконечного обхода.
        let mut broken = movie(b"isom", Some((10, 10)));
        broken[16..20].copy_from_slice(&u32::MAX.to_be_bytes());
        assert!(read_recording(broken).is_ok());
        let mut deep = block(b"free", &[]);
        for _ in 0..200 {
            deep = block(b"moov", &deep);
        }
        let deep = [block(b"ftyp", b"isom"), deep].concat();
        assert!(read_recording(deep).is_ok());
    }
}
