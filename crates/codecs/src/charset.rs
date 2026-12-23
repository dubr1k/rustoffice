//! Кодировки текста: определение, чтение и запись.

use std::borrow::Cow;

use chardetng::{EncodingDetector, Iso2022JpDetection, Utf8Detection};
use encoding_rs::{Encoding, UTF_8, UTF_16BE, UTF_16LE};

/// Известная кодировка.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Charset(&'static Encoding);

impl Default for Charset {
    fn default() -> Self {
        Self::UTF_8
    }
}

/// Сколько байтов просматривает определение кодировки.
const SAMPLE: usize = 1 << 20;

impl Charset {
    pub const UTF_8: Self = Self(UTF_8);

    /// Кодировки, из которых выбирает пользователь.
    pub const CHOICES: [&'static str; 14] = [
        "UTF-8",
        "UTF-16LE",
        "UTF-16BE",
        "windows-1251",
        "IBM866",
        "KOI8-R",
        "windows-1252",
        "windows-1250",
        "windows-1253",
        "windows-1254",
        "Shift_JIS",
        "gb18030",
        "Big5",
        "EUC-KR",
    ];

    /// По имени из файла или запроса: `utf-8`, `cp1251`, `windows-1251`.
    pub fn by_name(name: &str) -> Option<Self> {
        Encoding::for_label(name.trim().as_bytes()).map(Self)
    }

    /// По номеру кодовой страницы Windows.
    pub fn by_code_page(page: u32) -> Option<Self> {
        let name = match page {
            866 => "ibm866",
            874 => "windows-874",
            932 => "shift_jis",
            936 => "gbk",
            949 => "euc-kr",
            950 => "big5",
            1200 => "utf-16le",
            1201 => "utf-16be",
            1250..=1258 => return Self::by_name(&format!("windows-{page}")),
            10_000 => "macintosh",
            10_007 => "x-mac-cyrillic",
            20_866 => "koi8-r",
            21_866 => "koi8-u",
            28_591 => "windows-1252",
            28_592..=28_606 => return Self::by_name(&format!("iso-8859-{}", page - 28_590)),
            54_936 => "gb18030",
            65_001 => "utf-8",
            _ => return None,
        };
        Self::by_name(name)
    }

    /// Определяет кодировку по метке порядка байтов и содержимому.
    pub fn detect(bytes: &[u8]) -> Self {
        if let Some((known, _)) = Encoding::for_bom(bytes) {
            return Self(known);
        }
        let sample = &bytes[..bytes.len().min(SAMPLE)];
        if let Some(wide) = wide(sample) {
            return Self(wide);
        }
        if std::str::from_utf8(bytes).is_ok() {
            return Self::UTF_8;
        }
        let mut detector = EncodingDetector::new(Iso2022JpDetection::Deny);
        detector.feed(sample, true);
        Self(detector.guess(None, Utf8Detection::Deny))
    }

    pub fn name(self) -> &'static str {
        self.0.name()
    }

    /// Текст без метки порядка байтов. Второе значение — были ли байты,
    /// которых в кодировке нет: на их месте стоит знак замены.
    pub fn decode(self, bytes: &[u8]) -> (Cow<'_, str>, bool) {
        self.0.decode_with_bom_removal(bytes)
    }

    /// Байты без метки порядка байтов. Второе значение — все ли знаки есть в
    /// кодировке.
    pub fn encode(self, text: &str) -> (Vec<u8>, bool) {
        let units = text.encode_utf16();
        if self.0 == UTF_16LE {
            return (units.flat_map(u16::to_le_bytes).collect(), true);
        }
        if self.0 == UTF_16BE {
            return (units.flat_map(u16::to_be_bytes).collect(), true);
        }
        let (bytes, _, has_errors) = self.0.encode(text);
        (bytes.into_owned(), !has_errors)
    }
}

/// UTF-16 без метки: у обычного текста каждый второй байт почти всегда
/// одинаков, а нулевых байтов в других кодировках не бывает.
fn wide(sample: &[u8]) -> Option<&'static Encoding> {
    let zeros = |start: usize| {
        let bytes = sample.iter().skip(start).step_by(2);
        bytes.filter(|byte| **byte == 0).count()
    };
    let (even, odd) = (zeros(0), zeros(1));
    let enough = (sample.len() / 20).max(1);
    match (even, odd) {
        (0, odd) if odd >= enough => Some(UTF_16LE),
        (even, 0) if even >= enough => Some(UTF_16BE),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "Город;Сумма\r\nМосква;1250\r\nКазань;980\r\n";

    #[test]
    fn russian_text_is_recognized() {
        for name in ["utf-8", "windows-1251", "utf-16le", "utf-16be"] {
            let known = Charset::by_name(name).unwrap();
            let (bytes, is_whole) = known.encode(TEXT);
            assert!(is_whole);
            assert_eq!(Charset::detect(&bytes), known, "{name}");
            assert_eq!(known.decode(&bytes), (TEXT.into(), false));
        }
    }

    #[test]
    fn marks_and_foreign_letters() {
        let marked = [b"\xEF\xBB\xBF".as_slice(), TEXT.as_bytes()].concat();
        assert_eq!(Charset::detect(&marked).decode(&marked).0, TEXT);
        let narrow = Charset::by_code_page(1251).unwrap();
        assert_eq!(narrow.name(), "windows-1251");
        assert!(!narrow.encode("日本").1);
        assert_eq!(Charset::by_code_page(1), None);
        for name in Charset::CHOICES {
            assert_eq!(Charset::by_name(name).unwrap().name(), name);
        }
    }
}
