use ro_documents::DocumentError;
use ro_export::ExportError;
use ro_i18n::{Language, Localize, localized_error, tr};
use ro_tasks::Cancelled;

use crate::MAX_RECORDS;

/// Почему документы не собраны.
#[derive(Debug)]
pub enum MergeError {
    /// Рассылку составляют из документа Writer.
    NotWriter,
    /// Получателей читают из книги.
    NotTable,
    /// Другое расширение готовых файлов. Рядом допустимое.
    Format(&'static str),
    NoFields,
    /// В таблице нет этих столбцов.
    NoColumns(Vec<String>),
    /// В таблице нет строк с данными.
    Empty,
    Address(String),
    /// Диапазон слишком велик для списка получателей.
    Size,
    TooMany(usize),
    TooLarge,
    Cancelled,
    Edit(ro_writer::EditError),
    Document(DocumentError),
    Export(ExportError),
}

impl Localize for MergeError {
    fn localize(&self, language: Language) -> String {
        match self {
            Self::NotWriter => tr!(
                language,
                "рассылку составляют из документа DOCX",
                "a mail merge starts from a DOCX document"
            ),
            Self::NotTable => tr!(
                language,
                "данные рассылки читаются из книги XLSX",
                "mail merge data comes from an XLSX workbook"
            ),
            Self::Format(own) => tr!(
                language,
                "готовые файлы записываются в .{own} или .pdf",
                "merged files are written as .{own} or .pdf"
            ),
            Self::NoFields => tr!(
                language,
                "в документе нет полей рассылки",
                "the document has no merge fields"
            ),
            Self::NoColumns(names) => {
                let names = names.join(", ");
                tr!(
                    language,
                    "в таблице нет столбцов: {names}",
                    "the table has no such columns: {names}"
                )
            }
            Self::Empty => tr!(
                language,
                "в таблице нет строк с данными под заголовками",
                "the table has no data rows under its headers"
            ),
            Self::Address(at) => tr!(
                language,
                "в книге нет листа или диапазона «{at}»",
                "the workbook has no sheet or range \"{at}\""
            ),
            Self::Size => tr!(
                language,
                "диапазон слишком велик для рассылки",
                "the range is too large for a mail merge"
            ),
            Self::TooMany(count) => tr!(
                language,
                "в таблице {count} строк, за один раз собирается до {MAX_RECORDS} документов",
                "the table has {count} rows; up to {MAX_RECORDS} documents are made at once"
            ),
            Self::TooLarge => tr!(
                language,
                "готовые файлы занимают больше 1 ГБ, разделите таблицу",
                "the merged files take more than 1 GB; split the table"
            ),
            Self::Cancelled => tr!(language, "отменено", "cancelled"),
            Self::Edit(error) => error.localize(language),
            Self::Document(error) => error.localize(language),
            Self::Export(error) => error.localize(language),
        }
    }
}

localized_error!(MergeError);

impl From<Cancelled> for MergeError {
    fn from(_: Cancelled) -> Self {
        Self::Cancelled
    }
}

impl From<ExportError> for MergeError {
    fn from(error: ExportError) -> Self {
        match error {
            ExportError::Cancelled => Self::Cancelled,
            error => Self::Export(error),
        }
    }
}
