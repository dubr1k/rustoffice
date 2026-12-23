//! Записанный звук: один канал, 16 бит.

use crate::wave::Wave;

/// Отсчётов в секунду. Речи этого достаточно, а час занимает 173 МБ.
pub(crate) const RATE: u32 = 24_000;
const HEADER: usize = 44;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sound {
    samples: Vec<i16>,
}

impl Sound {
    /// `late` — сколько миллисекунд прошло от начала записи до первого
    /// отсчёта. Система включает микрофон не сразу.
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    pub(crate) fn new(bytes: &[u8], late: f64) -> Self {
        let (pairs, _) = bytes.as_chunks::<2>();
        let mut samples = vec![0; at(late)];
        samples.extend(pairs.iter().map(|pair| i16::from_le_bytes(*pair)));
        Self { samples }
    }

    /// Звук файла WAV с нашими частотой и числом каналов.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub(crate) fn from_wav(bytes: &[u8]) -> Option<Self> {
        let own = Wave::read(bytes).filter(|own| (own.rate, own.channels) == (RATE, 1))?;
        Some(Self {
            samples: own.samples,
        })
    }

    /// Части записи подряд. Границы — в миллисекундах от её начала.
    pub fn parts(&self, spans: &[(f64, f64)]) -> Self {
        let last = self.samples.len();
        let parts = spans.iter().map(|(from, to)| {
            let from = at(*from).min(last);
            &self.samples[from..at(*to).clamp(from, last)]
        });
        Self {
            samples: parts.collect::<Vec<_>>().concat(),
        }
    }

    /// Длительность в миллисекундах.
    pub fn duration(&self) -> u32 {
        let length = self.samples.len() as u64 * 1000 / u64::from(RATE);
        u32::try_from(length).unwrap_or(u32::MAX)
    }

    /// Ни одного звука: микрофон выключен или система его не отдаёт.
    pub fn is_silent(&self) -> bool {
        self.samples.iter().all(|sample| *sample == 0)
    }

    /// Файл WAV.
    pub fn wav(&self) -> Vec<u8> {
        let length = self.samples.len() * 2;
        let mut output = Vec::with_capacity(HEADER + length);
        output.extend(header(u32::try_from(length).unwrap_or(u32::MAX - 36)));
        output.extend(self.samples.iter().flat_map(|sample| sample.to_le_bytes()));
        output
    }
}

/// Номер отсчёта для времени в миллисекундах.
fn at(time: f64) -> usize {
    (time.max(0.0) * f64::from(RATE) / 1000.0).round() as usize
}

fn header(length: u32) -> [u8; HEADER] {
    let mut output = [0; HEADER];
    let mut put = |at: usize, bytes: &[u8]| output[at..at + bytes.len()].copy_from_slice(bytes);
    put(0, b"RIFF");
    put(4, &(length + 36).to_le_bytes());
    put(8, b"WAVEfmt ");
    put(16, &16_u32.to_le_bytes());
    // Без сжатия, один канал.
    put(20, &1_u16.to_le_bytes());
    put(22, &1_u16.to_le_bytes());
    put(24, &RATE.to_le_bytes());
    put(28, &(RATE * 2).to_le_bytes());
    put(32, &2_u16.to_le_bytes());
    put(34, &16_u16.to_le_bytes());
    put(36, b"data");
    put(40, &length.to_le_bytes());
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sound_survives_the_file() {
        let sound = Sound::new(&[1, 0, 254, 255], 0.0);
        assert_eq!(sound.samples, [1, -2]);
        assert!(!sound.is_silent() && Sound::default().is_silent());
        assert_eq!(Sound::from_wav(&sound.wav()), Some(sound.clone()));
        // Чужой раздел перед звуком пропускается, обрыв не мешает.
        let mut file = sound.wav();
        file.splice(36..36, *b"FLLR\x03\0\0\0abc\0");
        file.pop();
        assert_eq!(Sound::from_wav(&file).unwrap().samples, [1]);
        assert_eq!(Sound::from_wav(b"RIFF\0\0\0\0WAVE"), None);
        let mut stereo = sound.wav();
        stereo[22] = 2;
        assert_eq!(Sound::from_wav(&stereo), None);
    }

    #[test]
    fn parts_follow_the_time() {
        let samples: Vec<u8> = (0..240_i16).flat_map(i16::to_le_bytes).collect();
        // Десять миллисекунд тишины и десять звука.
        let sound = Sound::new(&samples, 10.0);
        assert_eq!(sound.duration(), 20);
        let part = sound.parts(&[(10.0, 11.0), (19.0, 99.0), (99.0, 5.0)]);
        assert_eq!(part.samples.len(), 48);
        assert_eq!((part.samples[0], part.samples[24]), (0, 216));
    }
}
