//! Почему макрос остановился.

use ro_i18n::{Language, Localize, localized_error, tr};

use crate::fault::Fault;
use crate::host::Location;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Break {
    /// Ошибка, которую код мог бы перехватить.
    Fault(Fault),
    /// Обращение к файлам, программам или системе.
    Blocked(String),
    Time,
    Memory,
    Cancelled,
    /// Оператор `End`: обычное завершение.
    End,
}

impl From<Fault> for Break {
    fn from(fault: Fault) -> Self {
        Self::Fault(fault)
    }
}

/// Остановка вместе с местом в коде.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    pub reason: Break,
    pub location: Option<Location>,
}

impl Localize for Failure {
    fn localize(&self, language: Language) -> String {
        let text = match &self.reason {
            Break::Fault(fault) => {
                let (number, text) = (fault.number, fault.localize(language));
                tr!(
                    language,
                    "ошибка {number}: {text}",
                    "error {number}: {text}"
                )
            }
            Break::Blocked(word) => tr!(
                language,
                "«{word}» обращается к файлам, программам или системе, макросам это запрещено",
                "“{word}” reaches for files, programs or the system, which macros may not do"
            ),
            Break::Time => language
                .pick("макрос работал слишком долго", "the macro ran for too long")
                .to_owned(),
            Break::Memory => language
                .pick(
                    "макрос занял слишком много памяти",
                    "the macro used too much memory",
                )
                .to_owned(),
            Break::Cancelled => language
                .pick("макрос остановлен", "the macro was stopped")
                .to_owned(),
            Break::End => language
                .pick("макрос завершён", "the macro ended")
                .to_owned(),
        };
        let Some(Location {
            module,
            procedure,
            line,
        }) = &self.location
        else {
            return text;
        };
        tr!(
            language,
            "{module}.{procedure}, строка {line}: {text}",
            "{module}.{procedure}, line {line}: {text}"
        )
    }
}

localized_error!(Failure);
