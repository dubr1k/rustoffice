use ro_i18n::{Language, Localize, localized_error, tr};
use ro_tasks::Cancelled;

use crate::Job;

/// Почему документ не напечатан.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PrintError {
    /// В системе нет службы печати.
    NoService,
    /// Система отказала. Её пояснение может быть пустым.
    Refused(String),
    /// Число копий вне пределов.
    Copies,
    /// Страницу не удалось подготовить для принтера.
    Page(String),
    Cancelled,
}

impl Localize for PrintError {
    fn localize(&self, language: Language) -> String {
        match self {
            Self::NoService => tr!(
                language,
                "в системе не найдена служба печати CUPS",
                "the CUPS printing service was not found"
            ),
            Self::Refused(reason) if reason.is_empty() => tr!(
                language,
                "система не приняла документ на печать",
                "the system did not accept the document for printing"
            ),
            Self::Refused(reason) => tr!(
                language,
                "система не приняла документ на печать: {reason}",
                "the system did not accept the document for printing: {reason}"
            ),
            Self::Copies => {
                let limit = Job::MAX_COPIES;
                tr!(
                    language,
                    "число копий должно быть от 1 до {limit}",
                    "the number of copies must be from 1 to {limit}"
                )
            }
            Self::Page(reason) => tr!(
                language,
                "страница не подготовлена к печати: {reason}",
                "the page was not prepared for printing: {reason}"
            ),
            Self::Cancelled => tr!(language, "печать остановлена", "printing was stopped"),
        }
    }
}

localized_error!(PrintError);

impl From<Cancelled> for PrintError {
    fn from(_: Cancelled) -> Self {
        Self::Cancelled
    }
}
