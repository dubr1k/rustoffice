use ro_documents::DocumentError;
use ro_i18n::{Language, Localize, localized_error};

/// Причина отказа. Имя и код завершения постоянны: на них опираются скрипты.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ErrorCode {
    /// Запрос составлен неверно или адресует несуществующий объект.
    InvalidRequest,
    NotFound,
    Unsupported,
    AccessDenied,
    /// Файл изменился после чтения или копия с таким именем уже есть.
    Conflict,
    VerificationFailed,
    Cancelled,
    /// Часть пакета выполнена, часть нет.
    Partial,
    /// Документ повреждён, защищён паролем или превышает пределы.
    Unreadable,
    /// Ошибка диска или внешнего процесса.
    Io,
}

impl ErrorCode {
    pub const ALL: [Self; 10] = [
        Self::InvalidRequest,
        Self::NotFound,
        Self::Unsupported,
        Self::AccessDenied,
        Self::Conflict,
        Self::VerificationFailed,
        Self::Cancelled,
        Self::Partial,
        Self::Unreadable,
        Self::Io,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::InvalidRequest => "invalid_request",
            Self::NotFound => "not_found",
            Self::Unsupported => "unsupported",
            Self::AccessDenied => "access_denied",
            Self::Conflict => "conflict",
            Self::VerificationFailed => "verification_failed",
            Self::Cancelled => "cancelled",
            Self::Partial => "partial",
            Self::Unreadable => "unreadable",
            Self::Io => "io",
        }
    }

    /// Код завершения CLI. Единица остаётся за непредвиденным сбоем.
    pub fn exit_code(self) -> u8 {
        match self {
            Self::InvalidRequest => 2,
            Self::Unsupported => 3,
            Self::AccessDenied => 4,
            Self::Conflict => 5,
            Self::VerificationFailed => 6,
            Self::Cancelled => 7,
            Self::Partial => 8,
            Self::NotFound => 9,
            Self::Unreadable => 10,
            Self::Io => 11,
        }
    }

    /// Имеет ли смысл повторить тот же запрос.
    pub fn is_retryable(self) -> bool {
        matches!(self, Self::Cancelled | Self::Io | Self::Partial)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandError {
    pub code: ErrorCode,
    russian: String,
    english: String,
    /// Номер операции в списке, если ошибка относится к ней.
    pub edit: Option<usize>,
}

impl CommandError {
    pub fn new(code: ErrorCode, message: &impl Localize) -> Self {
        Self {
            code,
            russian: message.localize(Language::Russian),
            english: message.localize(Language::English),
            edit: None,
        }
    }

    /// Ошибка с текстом, который собран на месте.
    pub fn with(code: ErrorCode, message: impl Fn(Language) -> String) -> Self {
        Self {
            code,
            russian: message(Language::Russian),
            english: message(Language::English),
            edit: None,
        }
    }

    pub fn invalid(message: &impl Localize) -> Self {
        Self::new(ErrorCode::InvalidRequest, message)
    }

    /// Привязывает ошибку к операции списка.
    pub(crate) fn in_edit(mut self, index: usize) -> Self {
        self.edit = Some(index);
        self
    }

    pub fn unknown_address(at: &str) -> Self {
        Self::with(ErrorCode::NotFound, |language| {
            ro_i18n::tr!(
                language,
                "в документе нет адреса «{at}»",
                "the document has no address \"{at}\""
            )
        })
    }
}

impl Localize for CommandError {
    fn localize(&self, language: Language) -> String {
        language.pick(&self.russian, &self.english).clone()
    }
}

localized_error!(CommandError);

impl From<DocumentError> for CommandError {
    fn from(error: DocumentError) -> Self {
        let code = match error {
            DocumentError::Unsupported(_) | DocumentError::Locked { .. } => ErrorCode::Unsupported,
            DocumentError::Extension(_) => ErrorCode::InvalidRequest,
            DocumentError::Unreadable { .. } => ErrorCode::Unreadable,
            DocumentError::Verification { .. } => ErrorCode::VerificationFailed,
        };
        Self::new(code, &error)
    }
}
