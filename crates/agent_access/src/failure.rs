use ro_commands::{CommandError, ErrorCode};
use ro_documents::DocumentError;
use ro_i18n::{Language, Localize, Phrase, localized_error};
use ro_ocr::OcrError;
use ro_storage::{Fingerprint, StorageError};
use ro_tasks::Cancelled;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Отказ с причиной, которую понимают и человек, и скрипт.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Failure {
    #[serde(serialize_with = "write_code", deserialize_with = "read_code")]
    pub code: ErrorCode,
    russian: String,
    english: String,
    /// Номер операции, в которой найдена ошибка.
    pub edit: Option<usize>,
    /// Текущая ревизия файла, если запрос относился к другой.
    pub revision: Option<String>,
    /// Адреса, которые нужно прочитать заново.
    pub reread: Vec<String>,
}

fn write_code<S: Serializer>(code: &ErrorCode, output: S) -> Result<S::Ok, S::Error> {
    output.serialize_str(code.id())
}

fn read_code<'a, D: Deserializer<'a>>(input: D) -> Result<ErrorCode, D::Error> {
    let id = String::deserialize(input)?;
    let mut known = ErrorCode::ALL.into_iter();
    let found = known.find(|code| code.id() == id);
    found.ok_or_else(|| serde::de::Error::custom("неизвестная причина"))
}

impl Failure {
    pub fn new(code: ErrorCode, message: &impl Localize) -> Self {
        Self::with(code, |language| message.localize(language))
    }

    pub fn with(code: ErrorCode, message: impl Fn(Language) -> String) -> Self {
        Self {
            code,
            russian: message(Language::Russian),
            english: message(Language::English),
            edit: None,
            revision: None,
            reread: Vec::new(),
        }
    }

    /// Привязывает ошибку к операции списка.
    pub(crate) fn in_edit(mut self, index: usize) -> Self {
        self.edit = Some(index);
        self
    }

    /// Файл уже другой: называет текущую ревизию и что перечитать.
    pub(crate) fn stale(message: &Phrase, revision: &Fingerprint, reread: Vec<String>) -> Self {
        Self {
            revision: Some(revision.to_string()),
            reread,
            ..Self::new(ErrorCode::Conflict, message)
        }
    }

    pub(crate) fn invalid(russian: &'static str, english: &'static str) -> Self {
        Self::new(ErrorCode::InvalidRequest, &Phrase::new(russian, english))
    }
}

impl Localize for Failure {
    fn localize(&self, language: Language) -> String {
        language.pick(&self.russian, &self.english).clone()
    }
}

localized_error!(Failure);

impl From<CommandError> for Failure {
    fn from(error: CommandError) -> Self {
        Self {
            edit: error.edit,
            ..Self::new(error.code, &error)
        }
    }
}

impl From<DocumentError> for Failure {
    fn from(error: DocumentError) -> Self {
        if let DocumentError::Locked { is_tried } = &error {
            // Пароль называет человек при запуске, в запросе ему не место.
            let message = match is_tried {
                false => Phrase::new(
                    "документ защищён паролем. Пользователь должен запустить программу с --passwords <файл>",
                    "the document is password-protected. The user has to start the program with --passwords <file>",
                ),
                true => Phrase::new(
                    "документ защищён паролем, в файле --passwords подходящего нет",
                    "the document is password-protected and the --passwords file has no matching password",
                ),
            };
            return Self::new(ErrorCode::Unsupported, &message);
        }
        CommandError::from(error).into()
    }
}

impl From<StorageError> for Failure {
    fn from(error: StorageError) -> Self {
        let code = match &error {
            StorageError::Exists(_) | StorageError::ChangedOutside(_) => ErrorCode::Conflict,
            StorageError::NotFound(_) => ErrorCode::NotFound,
            StorageError::NotAFile(_) | StorageError::Outside(_) => ErrorCode::InvalidRequest,
            StorageError::TooLarge { .. } => ErrorCode::Unreadable,
            StorageError::Verification(_) => ErrorCode::VerificationFailed,
            StorageError::Io { .. } => ErrorCode::Io,
        };
        Self::new(code, &error)
    }
}

impl From<OcrError> for Failure {
    fn from(error: OcrError) -> Self {
        let code = match &error {
            OcrError::NotInstalled | OcrError::MissingLanguage { .. } => ErrorCode::Unsupported,
            OcrError::InvalidLanguage(_) | OcrError::Page(_) => ErrorCode::InvalidRequest,
            OcrError::Cancelled => ErrorCode::Cancelled,
            OcrError::Failed(_) | OcrError::TimedOut | OcrError::Io(_) => ErrorCode::Io,
        };
        Self::new(code, &error)
    }
}

impl From<Cancelled> for Failure {
    fn from(_: Cancelled) -> Self {
        let message = Phrase::new("действие отменено", "the action was cancelled");
        Self::new(ErrorCode::Cancelled, &message)
    }
}
