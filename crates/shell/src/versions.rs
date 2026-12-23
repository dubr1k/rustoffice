//! Прежние версии документа: сравнение и возврат. Функции выполняются в фоне.

use std::path::Path;

use ro_commands::{Difference, compare};
use ro_documents::{OpenDocument, OpenOptions};
use ro_i18n::{Language, Localize, tr};
use ro_storage::{Version, Versions, read};

use crate::Tab;

fn parse(path: &Path, bytes: Vec<u8>, options: &OpenOptions) -> Result<OpenDocument, String> {
    let extension = path.extension().unwrap_or_default();
    let document = OpenDocument::open_own(bytes, &extension.to_string_lossy(), options);
    document.map_err(|error| error.localize(options.environment.language))
}

/// Документ из прежней версии.
pub fn open_version(
    versions: &Versions,
    path: &Path,
    version: &Version,
    options: &OpenOptions,
) -> Result<OpenDocument, String> {
    let bytes = versions.load(path, version);
    let bytes = bytes.map_err(|error| error.localize(options.environment.language))?;
    parse(path, bytes, options)
}

/// Другой файл, с которым сравнивают документ.
pub fn open_other(path: &Path, options: &OpenOptions) -> Result<OpenDocument, String> {
    let bytes = read(path, options.limits.max_file_bytes);
    let bytes = bytes.map_err(|error| error.localize(options.environment.language))?;
    parse(path, bytes, options)
}

/// Чем второй документ отличается от первого: текст и формулы.
pub fn differences(
    before: &OpenDocument,
    after: &OpenDocument,
    language: Language,
) -> Result<Vec<Difference>, String> {
    if before.kind() != after.kind() {
        let (one, other) = (before.kind().name(), after.kind().name());
        let (one, other) = (one.get(language), other.get(language));
        return Err(tr!(
            language,
            "сравнить можно документы одного вида, а это {one} и {other}",
            "only documents of one kind can be compared, these are {one} and {other}"
        ));
    }
    compare(before, after, language).map_err(|error| error.localize(language))
}

/// Кладёт состояние документа в историю под этим названием.
pub fn keep(
    versions: &Versions,
    path: &Path,
    document: &OpenDocument,
    name: Option<&str>,
    language: Language,
) -> Result<(), String> {
    let bytes = document.write_private();
    let bytes = bytes.map_err(|error| error.localize(language))?;
    let kept = versions.add(path, &bytes, name);
    match kept.map_err(|error| error.localize(language))? {
        true => Ok(()),
        false => Err(language
            .pick(
                "документ слишком велик для истории версий",
                "the document is too large for the version history",
            )
            .to_owned()),
    }
}

impl Tab {
    /// Ставит на место документа его прежнюю версию. Файл не меняется, пока
    /// документ не сохранят.
    pub fn replace(&mut self, mut document: OpenDocument) {
        document.mark_unsaved();
        self.document = document;
        self.drafted = None;
    }
}
