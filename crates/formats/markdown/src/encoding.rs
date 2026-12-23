//! Кодировки, которые определяются однозначно.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Encoding {
    #[default]
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
}

impl Encoding {
    pub fn name(self) -> &'static str {
        match self {
            Self::Utf8 => "UTF-8",
            Self::Utf8Bom => "UTF-8 BOM",
            Self::Utf16Le => "UTF-16 LE",
            Self::Utf16Be => "UTF-16 BE",
        }
    }

    fn mark(self) -> &'static [u8] {
        match self {
            Self::Utf8 => &[],
            Self::Utf8Bom => &[0xEF, 0xBB, 0xBF],
            Self::Utf16Le => &[0xFF, 0xFE],
            Self::Utf16Be => &[0xFE, 0xFF],
        }
    }

    /// Без метки порядка байтов файл считается UTF-8.
    pub(crate) fn detect(bytes: &[u8]) -> Self {
        [Self::Utf8Bom, Self::Utf16Le, Self::Utf16Be]
            .into_iter()
            .find(|encoding| bytes.starts_with(encoding.mark()))
            .unwrap_or_default()
    }

    /// Номер первого неверного байта, если текст не соответствует кодировке.
    pub(crate) fn decode(self, bytes: &[u8]) -> Result<String, usize> {
        let mark = self.mark().len();
        let body = &bytes[mark..];
        let wide = |unit: fn([u8; 2]) -> u16| {
            let (pairs, rest) = body.as_chunks::<2>();
            if !rest.is_empty() {
                return Err(bytes.len() - 1);
            }
            let mut at = mark;
            char::decode_utf16(pairs.iter().map(|pair| unit(*pair)))
                .map(|symbol| {
                    let symbol = symbol.map_err(|_| at)?;
                    at += symbol.len_utf16() * 2;
                    Ok(symbol)
                })
                .collect()
        };
        match self {
            Self::Utf8 | Self::Utf8Bom => match std::str::from_utf8(body) {
                Ok(text) => Ok(text.to_owned()),
                Err(error) => Err(mark + error.valid_up_to()),
            },
            Self::Utf16Le => wide(u16::from_le_bytes),
            Self::Utf16Be => wide(u16::from_be_bytes),
        }
    }

    pub(crate) fn encode(self, text: &str) -> Vec<u8> {
        let mut output = self.mark().to_vec();
        match self {
            Self::Utf8 | Self::Utf8Bom => output.extend_from_slice(text.as_bytes()),
            Self::Utf16Le => output.extend(text.encode_utf16().flat_map(u16::to_le_bytes)),
            Self::Utf16Be => output.extend(text.encode_utf16().flat_map(u16::to_be_bytes)),
        }
        output
    }
}
