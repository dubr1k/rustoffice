//! Рассылка. Документ с полями `MERGEFIELD` и таблица дают по готовому
//! документу на каждую строку. Пакет ничего не читает с диска и не пишет.

mod error;
mod names;
mod table;

use std::path::{Path, PathBuf};

use ro_documents::{OpenDocument, Opened};
use ro_export::{Format, Order, Source, export};
use ro_i18n::Language;
use ro_session::Session;
use ro_tasks::Cancel;

pub use error::MergeError;
pub use table::Table;

/// Столько документов собирается за один раз.
pub const MAX_RECORDS: usize = 1000;
/// Готовые файлы ждут записи в памяти.
const MAX_BYTES: usize = 1 << 30;

/// Готовый документ одной строки.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Merged {
    pub path: PathBuf,
    /// Номер строки данных с единицы, без строки заголовков.
    pub record: usize,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Outcome {
    pub files: Vec<Merged>,
    /// Поля, для которых в таблице нет столбца.
    pub missing: Vec<String>,
    /// Часть нарисованного в PDF передана неточно.
    pub has_losses: bool,
}

/// Собирает документы. Имя файла в `target` может содержать столбцы:
/// `Договор {Номер}.docx`, без них файлы получают номера строк.
pub fn merge(
    source: &Source,
    table: &Table,
    target: &Path,
    language: Language,
    cancel: &Cancel,
    progress: &dyn Fn(usize, usize),
) -> Result<Outcome, MergeError> {
    let OpenDocument::Writer(opened) = &source.document else {
        return Err(MergeError::NotWriter);
    };
    let extension = target.extension().unwrap_or_default().to_string_lossy();
    let extension = extension.to_lowercase();
    let is_pdf = Format::from_id(&extension) == Some(Format::Pdf);
    if !is_pdf && extension != source.document.plain_extension() {
        return Err(MergeError::Format(source.document.plain_extension()));
    }
    let document = opened.session.model();
    let fields = document.merge_fields();
    if fields.is_empty() {
        return Err(MergeError::NoFields);
    }
    let missing: Vec<String> = fields
        .iter()
        .filter(|name| !table.has(name))
        .cloned()
        .collect();
    if missing.len() == fields.len() {
        return Err(MergeError::NoColumns(missing));
    }
    let count = table.rows.len();
    if count == 0 {
        return Err(MergeError::Empty);
    }
    if count > MAX_RECORDS {
        return Err(MergeError::TooMany(count));
    }
    let paths = names::paths(target, table)?;
    let mut outcome = Outcome {
        missing,
        ..Outcome::default()
    };
    let mut size = 0;
    for (index, path) in paths.into_iter().enumerate() {
        cancel.check()?;
        progress(index, count);
        let model = document.merged(&table.record(index));
        let model = model.map_err(MergeError::Edit)?;
        let ready = OpenDocument::Writer(Box::new(Opened {
            file: opened.file.clone(),
            session: Session::new(model),
            origin: None,
            // Письма защищены так же, как шаблон.
            password: opened.password.clone(),
            viewing: None,
        }));
        let bytes = match is_pdf {
            true => {
                let own = Source {
                    document: ready,
                    ..source.clone()
                };
                let order = Order::new(Format::Pdf, language);
                let done = export(own, &order, cancel, &|_, _| {})?;
                outcome.has_losses |= done.has_losses;
                let mut files = done.files.into_iter();
                files.next().map(|file| file.bytes).unwrap_or_default()
            }
            false => ready.write_as(&extension).map_err(MergeError::Document)?,
        };
        size += bytes.len();
        if size > MAX_BYTES {
            return Err(MergeError::TooLarge);
        }
        outcome.files.push(Merged {
            path,
            record: index + 1,
            bytes,
        });
    }
    Ok(outcome)
}
