//! Общие шаги сборки.

use ro_commands::{Change, Edit, plan};
use ro_documents::{DocumentKind, OpenDocument, OpenOptions};
use ro_i18n::{Localize, Phrase};
use serde::Deserialize;

const LABEL: Phrase = Phrase::new("Шаблон", "Template");

pub(crate) fn blank(kind: DocumentKind, options: &OpenOptions) -> Result<OpenDocument, String> {
    let language = options.environment.language;
    OpenDocument::blank(kind, options).map_err(|error| error.localize(language))
}

pub(crate) fn open(bytes: Vec<u8>, options: &OpenOptions) -> Result<OpenDocument, String> {
    let language = options.environment.language;
    OpenDocument::open(bytes, options).map_err(|error| error.localize(language))
}

/// Тот же документ без истории правок: отмена не должна убирать заготовку.
pub(crate) fn reopened(
    document: &OpenDocument,
    options: &OpenOptions,
) -> Result<OpenDocument, String> {
    let language = options.environment.language;
    let bytes = document.write().map_err(|error| error.localize(language))?;
    open(bytes, options)
}

pub(crate) fn parse<'a, T: Deserialize<'a>>(content: &'a str) -> Result<T, String> {
    serde_json::from_str(content).map_err(|error| error.to_string())
}

/// Применяет операции и возвращает перечень изменений.
pub(crate) fn apply(
    document: &mut OpenDocument,
    edits: &[Edit],
    options: &OpenOptions,
) -> Result<Vec<Change>, String> {
    let language = options.environment.language;
    if edits.is_empty() {
        return Ok(Vec::new());
    }
    let planned = plan(document, edits, LABEL, language);
    let planned = planned.map_err(|error| error.localize(language))?;
    let changes = planned.changes.clone();
    planned
        .apply(document)
        .map_err(|error| error.localize(language))?;
    Ok(changes)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Book {
    edits: Vec<Edit>,
}

/// Книга описана готовыми операциями: адреса ячеек известны заранее.
pub(crate) fn sheets(content: &str, options: &OpenOptions) -> Result<OpenDocument, String> {
    let book: Book = parse(content)?;
    let mut document = blank(DocumentKind::Sheets, options)?;
    apply(&mut document, &book.edits, options)?;
    Ok(document)
}
