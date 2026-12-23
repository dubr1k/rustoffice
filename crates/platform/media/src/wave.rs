//! Файл WAV без сжатия.

/// Звук в 16 битах, каналы вперемежку.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Wave {
    pub rate: u32,
    pub channels: u16,
    pub samples: Vec<i16>,
}

impl Wave {
    /// `None` — не WAV или звук в нём сжат.
    pub fn read(bytes: &[u8]) -> Option<Self> {
        if bytes.get(..4)? != b"RIFF" || bytes.get(8..12)? != b"WAVE" {
            return None;
        }
        let mut at = 12;
        let mut format = None;
        loop {
            let name = bytes.get(at..at + 4)?;
            let length = u32::from_le_bytes(*bytes.get(at + 4..)?.first_chunk()?) as usize;
            let body = bytes.get(at + 8..)?;
            match name {
                b"fmt " => format = Some(Format::read(body.get(..length)?)?),
                // Длина бывает не дописана, если запись оборвалась.
                b"data" => {
                    let format = format?;
                    return Some(Self {
                        rate: format.rate,
                        channels: format.channels,
                        samples: format.samples(&body[..length.min(body.len())]),
                    });
                }
                _ => {}
            }
            at = at.checked_add(8 + length + length % 2)?;
        }
    }

    /// Длительность в секундах.
    #[cfg_attr(any(target_os = "macos", windows), allow(dead_code))]
    pub fn duration(&self) -> f64 {
        let frames = self.samples.len() / usize::from(self.channels);
        frames as f64 / f64::from(self.rate)
    }
}

struct Format {
    rate: u32,
    channels: u16,
    /// Байт в отсчёте.
    width: usize,
    is_real: bool,
}

impl Format {
    fn read(bytes: &[u8]) -> Option<Self> {
        let short = |at: usize| Some(u16::from_le_bytes(*bytes.get(at..)?.first_chunk()?));
        let kind = match short(0)? {
            // Расширенный заголовок называет вид звука в начале GUID.
            0xFFFE => short(24)?,
            kind => kind,
        };
        let bits = short(14)?;
        let own = Self {
            channels: short(2)?,
            rate: u32::from_le_bytes(*bytes.get(4..)?.first_chunk()?),
            width: usize::from(bits / 8),
            is_real: kind == 3,
        };
        let is_known = match kind {
            1 => matches!(bits, 8 | 16 | 24 | 32),
            3 => bits == 32,
            _ => false,
        };
        let is_usual = (1..=8).contains(&own.channels) && (4000..=384_000).contains(&own.rate);
        (is_known && is_usual).then_some(own)
    }

    fn samples(&self, bytes: &[u8]) -> Vec<i16> {
        let parts = bytes.chunks_exact(self.width);
        let own = parts.map(|part| match *part {
            [byte] => (i16::from(byte) - 128) << 8,
            [a, b, c, d] if self.is_real => {
                let value = f32::from_le_bytes([a, b, c, d]);
                (value * f32::from(i16::MAX)) as i16
            }
            // Младшие байты 24 и 32 бит неслышны.
            [.., low, high] => i16::from_le_bytes([low, high]),
            [] => 0,
        });
        own.collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(kind: u16, bits: u16, data: &[u8]) -> Vec<u8> {
        let mut output = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0".to_vec();
        output.extend(kind.to_le_bytes());
        output.extend(2_u16.to_le_bytes());
        output.extend(8000_u32.to_le_bytes());
        output.extend([0; 6]);
        output.extend(bits.to_le_bytes());
        // Чужой раздел нечётной длины дополняется до чётной.
        output.extend(b"LIST\x03\0\0\0abc\0data");
        output.extend((data.len() as u32).to_le_bytes());
        output.extend(data);
        output
    }

    #[test]
    fn every_plain_kind_becomes_sixteen_bits() {
        let samples = |kind, bits, data: &[u8]| Some(Wave::read(&file(kind, bits, data))?.samples);
        assert_eq!(samples(1, 8, &[128, 0]), Some(vec![0, -32_768]));
        assert_eq!(samples(1, 16, &[1, 0, 254, 255]), Some(vec![1, -2]));
        assert_eq!(samples(1, 24, &[9, 1, 0]), Some(vec![1]));
        assert_eq!(samples(1, 32, &[9, 9, 1, 0]), Some(vec![1]));
        assert_eq!(samples(3, 32, &2_f32.to_le_bytes()), Some(vec![i16::MAX]));
        // Сжатый звук и испорченный файл.
        assert_eq!(samples(0x55, 16, &[0; 4]), None);
        assert_eq!(Wave::read(b"RIFF\0\0\0\0WAVE"), None);
        assert_eq!(Wave::read(&file(1, 16, &[0; 4])[..30]), None);
        let whole = Wave::read(&file(1, 16, &[0; 32_000])).unwrap();
        assert!((whole.duration() - 1.0).abs() < 1e-9);
    }
}
