use ro_calc::{BookError, MAX_COLUMNS, MAX_ROWS};
use ro_i18n::{Language, Localize, localized_error, tr};

#[derive(Debug, Clone, PartialEq)]
pub enum DelimitedError {
    /// На лист столько строк или столбцов не помещается.
    TooLarge {
        rows: usize,
        columns: usize,
    },
    /// Это не текст.
    Binary,
    /// Кавычка открыта и не закрыта, номер строки с единицы.
    OpenQuote(usize),
    Book(BookError),
    /// Записанный текст читается иначе.
    Verification,
}

impl Localize for DelimitedError {
    fn localize(&self, language: Language) -> String {
        match self {
            Self::TooLarge { rows, columns } => tr!(
                language,
                "в файле {rows} строк и {columns} столбцов, а на лист помещается {MAX_ROWS} и {MAX_COLUMNS}",
                "the file has {rows} rows and {columns} columns, a sheet holds {MAX_ROWS} and {MAX_COLUMNS}"
            ),
            Self::Binary => tr!(
                language,
                "это двоичный файл, а не таблица в тексте",
                "this is a binary file, not a table in text"
            ),
            Self::OpenQuote(line) => tr!(
                language,
                "в строке {line} открыта кавычка, которая нигде не закрыта",
                "line {line} opens a quote that is never closed"
            ),
            Self::Book(error) => error.localize(language),
            Self::Verification => tr!(
                language,
                "записанная таблица читается иначе, файл не создан",
                "the written table reads back differently, the file was not created"
            ),
        }
    }
}

localized_error!(DelimitedError);

impl From<BookError> for DelimitedError {
    fn from(error: BookError) -> Self {
        Self::Book(error)
    }
}
