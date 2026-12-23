use ro_i18n::{Language, Localize, Phrase, localized_error, tr};

/// Почему документ не открылся или не записался.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DocumentError {
    /// Формат или правка пока не поддерживаются.
    Unsupported(Phrase),
    /// Office не откроет документ под таким расширением. Внутри — подходящее.
    Extension(&'static str),
    /// Документ открывается только по паролю.
    Locked {
        /// Известные пароли не подошли.
        is_tried: bool,
    },
    /// Файл повреждён или превышает пределы разбора.
    Unreadable { russian: String, english: String },
    /// Записанная копия прочиталась иначе, чем ожидалось.
    Verification { russian: String, english: String },
}

impl DocumentError {
    pub(crate) fn of(error: &impl Localize) -> Self {
        Self::Unreadable {
            russian: error.localize(Language::Russian),
            english: error.localize(Language::English),
        }
    }

    pub(crate) fn too_large(limit: u64) -> Self {
        Self::of(&ro_codecs::CodecError::Limit {
            what: Phrase::new("размер файла", "file size"),
            limit,
        })
    }

    pub(crate) fn verification(error: &impl Localize) -> Self {
        Self::Verification {
            russian: error.localize(Language::Russian),
            english: error.localize(Language::English),
        }
    }
}

impl Localize for DocumentError {
    fn localize(&self, language: Language) -> String {
        match self {
            Self::Extension(own) => tr!(
                language,
                "Office различает файлы с макросами и без них по расширению, этому документу подходит .{own}",
                "Office tells files with macros from files without them by the extension, this document needs .{own}"
            ),
            Self::Unsupported(what) => {
                let what = what.get(language);
                tr!(
                    language,
                    "пока не поддерживается: {what}",
                    "not supported yet: {what}"
                )
            }
            Self::Locked { is_tried: false } => tr!(
                language,
                "документ защищён паролем",
                "the document is password-protected"
            ),
            Self::Locked { is_tried: true } => tr!(
                language,
                "документ защищён паролем, известный пароль не подошёл",
                "the document is password-protected, the known password is wrong"
            ),
            Self::Unreadable { russian, english } | Self::Verification { russian, english } => {
                language.pick(russian, english).clone()
            }
        }
    }
}

localized_error!(DocumentError);

macro_rules! from_format {
    ($($error:ident in $crate_name:ident),*) => {$(
        impl From<$crate_name::$error> for DocumentError {
            fn from(error: $crate_name::$error) -> Self {
                match &error {
                    $crate_name::$error::Unsupported(what) => Self::Unsupported(*what),
                    $crate_name::$error::Verification { .. } => Self::verification(&error),
                    _ => Self::of(&error),
                }
            }
        }
    )*};
}

from_format!(DocxError in ro_docx, XlsxError in ro_xlsx, PptxError in ro_pptx, PdfError in ro_pdf_format);

impl From<ro_opc::OpcError> for DocumentError {
    fn from(error: ro_opc::OpcError) -> Self {
        Self::of(&error)
    }
}

impl From<ro_markdown_format::MarkdownError> for DocumentError {
    fn from(error: ro_markdown_format::MarkdownError) -> Self {
        match &error {
            ro_markdown_format::MarkdownError::Verification => Self::verification(&error),
            _ => Self::of(&error),
        }
    }
}
