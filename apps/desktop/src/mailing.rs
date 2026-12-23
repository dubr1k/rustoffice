//! Рассылка из окна: таблица получателей и запись готовых документов.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use rfd::AsyncFileDialog;
use ro_documents::{DocumentKind, OpenDocument};
use ro_i18n::{Language, Localize, Phrase, tr};
use ro_merge::{Table, merge};
use ro_session::DocumentId;
use ro_shell::{create, load};
use ro_tasks::Cancel;

use crate::app::App;
use crate::export::Material;
use crate::jobs::{Report, wait};

const TITLE: Phrase = Phrase::new("Рассылка", "Mail merge");

/// Прочитанная таблица получателей.
#[derive(Debug)]
pub struct Recipients {
    /// Документ, для которого её выбрали.
    pub document: DocumentId,
    pub path: PathBuf,
    pub sheets: Vec<String>,
    /// Выбранный лист.
    pub sheet: String,
    pub table: Table,
}

impl App {
    pub(crate) fn pick_recipients(&mut self) {
        let Some(document) = self.window.active().map(|tab| tab.document.id()) else {
            return;
        };
        let (options, language) = (self.options(), self.window.language);
        let kind = DocumentKind::Sheets;
        let picked = AsyncFileDialog::new()
            .set_title(language.pick("Таблица получателей", "Recipient table"))
            .add_filter(kind.name().get(language), kind.extensions())
            .pick_file();
        self.jobs.start(TITLE, None, move || match wait(picked) {
            Some(file) => {
                let path = file.path().to_owned();
                Report::Recipients(read(document, path, None, &options, language))
            }
            None => Report::Picked(Vec::new()),
        });
    }

    /// Берёт получателей с другого листа той же книги.
    pub(crate) fn read_recipients(&mut self, document: DocumentId, path: PathBuf, sheet: String) {
        let (options, language) = (self.options(), self.window.language);
        self.jobs.start(TITLE, None, move || {
            Report::Recipients(read(document, path, Some(sheet), &options, language))
        });
    }

    pub(crate) fn recipients_ready(&mut self, result: Result<Box<Recipients>, String>) {
        match result {
            Ok(found) => self.inspector.set_recipients(Arc::from(found)),
            Err(reason) => self.complain(&reason),
        }
    }

    /// Спрашивает имя и собирает документ на каждую строку.
    pub(crate) fn send_out(&mut self, recipients: Arc<Recipients>, is_pdf: bool) {
        let language = self.window.language;
        let Some(material) = self.material() else {
            return;
        };
        let Material {
            source,
            origin,
            stem,
            ..
        } = material;
        if source.document.id() != recipients.document {
            return;
        }
        let extension = match is_pdf {
            true => "pdf",
            false => source.document.plain_extension(),
        };
        let mut dialog = AsyncFileDialog::new()
            .set_title(TITLE.get(language))
            .set_file_name(format!("{stem}.{extension}"))
            .add_filter(extension.to_uppercase(), &[extension]);
        if let Some(folder) = origin.as_deref().and_then(Path::parent) {
            dialog = dialog.set_directory(folder);
        }
        let picked = dialog.save_file();
        let cancel = Cancel::new();
        self.jobs.start(TITLE, Some(cancel.clone()), move || {
            let Some(file) = wait(picked) else {
                return Report::Picked(Vec::new());
            };
            let target = named(file.path(), extension);
            let table = &recipients.table;
            let done = merge(&source, table, &target, language, &cancel, &|_, _| {});
            let done = done.map_err(|error| error.localize(language));
            Report::Exported(done.and_then(|outcome| {
                write(&outcome, origin.as_deref(), &cancel, language)?;
                Ok(summary(&outcome, language))
            }))
        });
    }
}

fn read(
    document: DocumentId,
    path: PathBuf,
    sheet: Option<String>,
    options: &ro_documents::OpenOptions,
    language: Language,
) -> Result<Box<Recipients>, String> {
    let loaded = load(&path, options, language)?;
    let OpenDocument::Sheets(opened) = &loaded.document else {
        return Err(ro_merge::MergeError::NotTable.localize(language));
    };
    let book = opened.session.model();
    let first = book.first_sheet().and_then(|id| book.book.sheet(id));
    let first = first.map(|sheet| sheet.name.to_string());
    let sheet = sheet.or(first).unwrap_or_default();
    let address = format!("'{}'!", sheet.replace('\'', "''"));
    let table = Table::read(&loaded.document, Some(&address), language);
    Ok(Box::new(Recipients {
        document,
        sheets: book
            .book
            .sheets()
            .iter()
            .map(|own| own.name.to_string())
            .collect(),
        sheet,
        table: table.map_err(|error| error.localize(language))?,
        path,
    }))
}

fn named(path: &Path, extension: &str) -> PathBuf {
    let own = path.extension().unwrap_or_default().to_string_lossy();
    if own.eq_ignore_ascii_case(extension) {
        return path.to_owned();
    }
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(".");
    name.push(extension);
    path.with_file_name(name)
}

/// Записывает новые файлы. Занятое имя останавливает рассылку до записи.
fn write(
    outcome: &ro_merge::Outcome,
    origin: Option<&Path>,
    cancel: &Cancel,
    language: Language,
) -> Result<(), String> {
    let mut files = outcome.files.iter();
    if let Some(file) = files.find(|file| std::fs::symlink_metadata(&file.path).is_ok()) {
        let name = file.path.file_name().unwrap_or_default().to_string_lossy();
        return Err(tr!(
            language,
            "в папке уже есть «{name}», выберите другое имя",
            "the folder already has “{name}”, choose another name"
        ));
    }
    let count = outcome.files.len();
    for (index, file) in outcome.files.iter().enumerate() {
        let done = match cancel.is_cancelled() {
            true => Err(ro_merge::MergeError::Cancelled.localize(language)),
            false => create(&file.path, &file.bytes, origin)
                .map(|_| ())
                .map_err(|error| error.localize(language)),
        };
        done.map_err(|reason| {
            tr!(
                language,
                "записано документов: {index} из {count}. {reason}",
                "documents written: {index} of {count}. {reason}"
            )
        })?;
    }
    Ok(())
}

fn summary(outcome: &ro_merge::Outcome, language: Language) -> String {
    let count = outcome.files.len();
    let mut text = tr!(
        language,
        "Рассылка готова, документов: {count}.",
        "The mail merge is ready, documents: {count}."
    );
    if !outcome.missing.is_empty() {
        let names = outcome.missing.join(", ");
        text.push_str(&tr!(
            language,
            " Нет столбцов для полей: {names}.",
            " Fields without a column: {names}."
        ));
    }
    if outcome.has_losses {
        text.push_str(language.pick(
            " Часть нарисованного передана неточно, просмотрите файлы.",
            " Some of the drawing was not carried over exactly, look through the files.",
        ));
    }
    text
}
