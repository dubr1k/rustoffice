use std::fs;
use std::path::Path;
use std::sync::Arc;

use ro_codecs::Limits;
use ro_commands::{Edit, Item, items, plan};
use ro_documents::{
    DocumentKind, OpenDocument, OpenOptions, PartChanges, part_changes, read_picture,
};
use ro_i18n::{Language, Localize, Phrase};
use ro_opc::Package;
use serde_json::Value;

const LABEL: Phrase = Phrase::new("Проверка", "Check");

/// Открытый эталон или его копия.
pub struct Sample {
    pub name: String,
    pub bytes: Arc<[u8]>,
    pub document: OpenDocument,
    language: Language,
}

impl Sample {
    pub fn open(folder: &Path, name: &str) -> Result<Self, String> {
        Self::open_in(folder, name, Language::Russian)
    }

    pub fn open_in(folder: &Path, name: &str, language: Language) -> Result<Self, String> {
        let bytes = fs::read(folder.join(name)).map_err(|error| format!("{name}: {error}"))?;
        Self::from_bytes(name, bytes, language)
    }

    pub fn from_bytes(name: &str, bytes: Vec<u8>, language: Language) -> Result<Self, String> {
        let mut options = OpenOptions::default();
        options.environment.language = language;
        let bytes: Arc<[u8]> = bytes.into();
        let document = OpenDocument::open(Arc::clone(&bytes), &options);
        Ok(Self {
            name: name.to_owned(),
            bytes,
            document: document.map_err(|error| error.localize(language))?,
            language,
        })
    }

    /// Применяет правки одним шагом отмены.
    pub fn apply(&mut self, edits: Value) -> Result<(), String> {
        let mut edits: Vec<Edit> =
            serde_json::from_value(edits).map_err(|error| error.to_string())?;
        for edit in &mut edits {
            // Файлы по запросу читает движок агентов, здесь изображение одно.
            if let Edit::AddImage { picture, .. } = edit {
                let found = read_picture(ro_fixtures::PICTURE.to_vec());
                *picture = Some(found.map_err(|error| error.localize(self.language))?);
            }
        }
        let plan = plan(&self.document, &edits, LABEL, self.language);
        plan.and_then(|plan| plan.apply(&mut self.document))
            .map_err(|error| error.localize(self.language))
    }

    /// Записывает документ и открывает результат заново.
    pub fn saved(&self) -> Result<Self, String> {
        let bytes = self.document.write();
        let bytes = bytes.map_err(|error| error.localize(self.language))?;
        Self::from_bytes(&self.name, bytes, self.language)
    }

    /// Проверяем один шаг истории на дисковом представлении документа.
    /// Возвращаем именно повторно открытый результат повтора правки.
    pub fn check_history(&mut self, check: &mut crate::Outcome) -> Result<Self, String> {
        let edited = self.saved()?;
        check.holds(
            "правка изменяет файл",
            self.document.is_dirty() && edited.bytes != self.bytes,
        );
        check.holds("отмена доступна", self.document.undo());
        check.holds(
            "отмена возвращает исходные байты",
            !self.document.is_dirty() && self.saved()?.bytes == self.bytes,
        );
        check.holds("повтор доступен", self.document.redo());
        let copy = self.saved()?;
        check.holds(
            "повтор возвращает байты после правки",
            self.document.is_dirty() && copy.bytes == edited.bytes,
        );
        Ok(copy)
    }

    pub fn kind(&self) -> DocumentKind {
        self.document.kind()
    }

    pub fn items(&self, at: Option<&str>) -> Result<Vec<Item>, String> {
        items(&self.document, at, self.language).map_err(|error| error.localize(self.language))
    }

    /// Текст по адресу. Несколько частей соединяются запятой.
    pub fn text(&self, at: &str) -> Result<String, String> {
        let texts: Vec<String> = self
            .items(Some(at))?
            .into_iter()
            .map(|item| item.text)
            .collect();
        Ok(texts.join(", "))
    }

    /// Формула ячейки в записи файла или `None`.
    pub fn detail(&self, at: &str, name: &str) -> Result<Option<Value>, String> {
        let item = self.items(Some(at))?.into_iter().next();
        Ok(item.and_then(|item| item.details.get(name).cloned()))
    }

    pub fn changes_from(&self, source: &Self) -> Result<PartChanges, String> {
        let limits = Limits::default();
        part_changes(self.kind(), &source.bytes, &self.bytes, limits)
            .map_err(|error| error.localize(self.language))
    }

    /// Содержимое части пакета Office.
    pub fn part(&self, name: &str) -> Result<String, String> {
        let package = Package::open(Arc::clone(&self.bytes), Limits::default());
        let package = package.map_err(|error| error.to_string())?;
        let part = package.part(name).map_err(|error| error.to_string())?;
        String::from_utf8(part.to_vec()).map_err(|error| error.to_string())
    }
}
