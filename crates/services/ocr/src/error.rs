use std::io;

use ro_i18n::{Language, Localize, localized_error, tr};
use ro_render_pdf::RenderError;
use ro_tasks::Cancelled;

#[derive(Debug)]
pub enum OcrError {
    /// Программа Tesseract не найдена.
    NotInstalled,
    /// Нет данных для языка.
    MissingLanguage {
        wanted: String,
        installed: Vec<String>,
    },
    InvalidLanguage(String),
    Page(RenderError),
    /// Процесс завершился с ошибкой. Текст показывается как есть.
    Failed(String),
    TimedOut,
    Cancelled,
    Io(io::Error),
}

impl From<Cancelled> for OcrError {
    fn from(_: Cancelled) -> Self {
        Self::Cancelled
    }
}

impl From<RenderError> for OcrError {
    fn from(error: RenderError) -> Self {
        Self::Page(error)
    }
}

impl From<io::Error> for OcrError {
    fn from(error: io::Error) -> Self {
        match error.kind() {
            io::ErrorKind::NotFound => Self::NotInstalled,
            _ => Self::Io(error),
        }
    }
}

impl Localize for OcrError {
    fn localize(&self, language: Language) -> String {
        match self {
            Self::NotInstalled => tr!(
                language,
                "Tesseract не найден. Установите его или укажите путь в RUSTOFFICE_TESSERACT",
                "Tesseract was not found. Install it or set its path in RUSTOFFICE_TESSERACT"
            ),
            Self::MissingLanguage { wanted, installed } => {
                let installed = installed.join(", ");
                tr!(
                    language,
                    "в Tesseract нет языка {wanted}, установлены: {installed}",
                    "Tesseract has no language {wanted}, installed: {installed}"
                )
            }
            Self::InvalidLanguage(text) => tr!(
                language,
                "языки записываются как rus+eng, получено: {text}",
                "write languages as rus+eng, received: {text}"
            ),
            Self::Page(error) => error.localize(language),
            Self::Failed(text) => tr!(
                language,
                "Tesseract сообщил об ошибке: {text}",
                "Tesseract reported an error: {text}"
            ),
            Self::TimedOut => tr!(
                language,
                "распознавание заняло слишком много времени",
                "recognition took too long"
            ),
            Self::Cancelled => tr!(
                language,
                "распознавание отменено",
                "recognition was cancelled"
            ),
            Self::Io(error) => {
                let code = error.raw_os_error().unwrap_or_default();
                tr!(
                    language,
                    "не удалось запустить Tesseract, системная ошибка {code}",
                    "could not run Tesseract, system error {code}"
                )
            }
        }
    }
}

localized_error!(OcrError);
