use crate::Family;
use ro_codecs::{CodecError, PatchError};
use ro_i18n::{Language, Localize, localized_error, tr};

#[derive(Debug)]
pub enum OpcError {
    Codec(CodecError),
    /// Архив не читается как ZIP.
    Container(String),
    DuplicatePart(String),
    UnsafeName(String),
    Encrypted,
    /// Архив другого семейства: в нём нет объявления типов частей.
    Foreign(Family),
    MissingPart(String),
    Patch {
        part: String,
        error: PatchError,
    },
}

impl Localize for OpcError {
    fn localize(&self, language: Language) -> String {
        match self {
            Self::Codec(error) => error.localize(language),
            Self::Container(detail) => tr!(
                language,
                "архив документа повреждён: {detail}",
                "the document archive is damaged: {detail}"
            ),
            Self::DuplicatePart(name) => tr!(
                language,
                "в архиве повторяется часть {name}",
                "the archive contains part {name} more than once"
            ),
            Self::UnsafeName(name) => tr!(
                language,
                "недопустимое имя части {name:?}",
                "unsafe part name {name:?}"
            ),
            Self::Encrypted => tr!(
                language,
                "документ защищён паролем",
                "the document is password protected"
            ),
            Self::Foreign(family) => match family {
                Family::OpenDocument => tr!(
                    language,
                    "это документ OpenDocument",
                    "this is an OpenDocument file"
                ),
                Family::IWork => {
                    tr!(language, "это документ iWork", "this is an iWork file")
                }
                Family::Unknown => tr!(
                    language,
                    "в архиве нет документа Office",
                    "the archive contains no Office document"
                ),
            },
            Self::MissingPart(name) => tr!(
                language,
                "в документе нет части {name}",
                "the document has no part {name}"
            ),
            Self::Patch { part, error } => {
                let error = error.localize(language);
                tr!(
                    language,
                    "правка части {part}: {error}",
                    "editing part {part}: {error}"
                )
            }
        }
    }
}

localized_error!(OpcError);

impl From<CodecError> for OpcError {
    fn from(error: CodecError) -> Self {
        Self::Codec(error)
    }
}
