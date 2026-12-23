use ro_codecs::{CodecError, Limits};
use ro_i18n::Phrase;
use ro_markdown::Source;

use crate::{Encoding, MarkdownError};

/// Свойства файла, которых нет в тексте.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MarkdownFile {
    encoding: Encoding,
}

impl MarkdownFile {
    pub fn open(bytes: &[u8], limits: Limits) -> Result<(Self, Source), MarkdownError> {
        if bytes.len() as u64 > limits.max_file_bytes {
            return Err(MarkdownError::Codec(CodecError::Limit {
                what: Phrase::new("размер файла", "file size"),
                limit: limits.max_file_bytes,
            }));
        }
        let encoding = Encoding::detect(bytes);
        let text = encoding
            .decode(bytes)
            .map_err(|offset| MarkdownError::Encoding {
                name: encoding.name(),
                offset,
            })?;
        if text.contains('\0') {
            return Err(MarkdownError::Binary);
        }
        Ok((Self { encoding }, Source::new(text)))
    }

    pub fn encoding(&self) -> Encoding {
        self.encoding
    }

    pub fn write(&self, source: &Source) -> Result<Vec<u8>, MarkdownError> {
        let bytes = self.encoding.encode(source.text());
        match self.encoding.decode(&bytes) {
            Ok(text) if text == source.text() => Ok(bytes),
            _ => Err(MarkdownError::Verification),
        }
    }
}
