//! Документы Pages, Numbers и Keynote в моделях редакторов RustOffice.
//!
//! Открытого описания формата нет. Файл — архив, внутри него объекты с
//! номерами: сообщения protobuf, сжатые Snappy. Вид объекта задан числом, а
//! смысл полей установлен по открытым разборам формата.

mod chart;
mod draw;
mod edit;
mod error;
mod file;
mod fonts;
mod ids;
mod keynote;
mod lost;
mod numbers;
mod pages;
mod paint;
mod preview;
mod remarks;
mod style;
mod table;
mod text;

pub use error::IworkError;

use std::sync::Arc;

use ro_codecs::Limits;
use ro_i18n::{Language, Phrase};
use ro_ledger::Ledger;
use ro_manuscript::Manuscript;
use ro_opc::{OpcError, Package};
use ro_slides::Presentation;

use file::File;
use lost::{Loss, Lost};

/// Программа, которая создала файл.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    Pages,
    Numbers,
    Keynote,
}

/// Что прочитано из файла.
pub enum Content {
    Text(Box<Manuscript>),
    Book(Box<Ledger>),
    Deck(Box<Presentation>),
    /// Снимок страниц: файл PDF.
    Pages(Vec<u8>),
}

pub struct Reading {
    pub family: Family,
    pub content: Content,
    /// Что из файла не перенесено.
    pub notices: Vec<Phrase>,
    /// Прочитан только снимок страниц, а не сам документ.
    pub is_preview: bool,
}

/// Читает документ. Если содержимое разобрать нельзя, остаётся снимок страниц,
/// который программы Apple кладут в файл.
pub fn read(bytes: Arc<[u8]>, limits: Limits, language: Language) -> Result<Reading, IworkError> {
    let package = Package::open_archive(bytes, limits).map_err(|error| match error {
        OpcError::Codec(error) => IworkError::Archive(error),
        _ => IworkError::Damaged,
    })?;
    match contents(package.clone(), language) {
        Err(IworkError::Locked) => Err(IworkError::Locked),
        Err(error) => {
            let content = preview::read(&package).ok_or(error)?;
            let mut lost = Lost::default();
            lost.add(Loss::Preview);
            Ok(Reading {
                family: preview::family(&package),
                content,
                notices: lost.phrases(),
                is_preview: true,
            })
        }
        read => read,
    }
}

fn contents(package: Package, language: Language) -> Result<Reading, IworkError> {
    let file = File::open(package)?;
    let family = file.family().ok_or(IworkError::Damaged)?;
    let (content, notices) = match family {
        Family::Pages => {
            let (own, notices, _) = pages::read(&file)?;
            (Content::Text(Box::new(own)), notices)
        }
        Family::Numbers => {
            let (own, notices, _) = numbers::read(&file, language)?;
            (Content::Book(Box::new(own)), notices)
        }
        Family::Keynote => {
            let (own, notices, _) = keynote::read(&file)?;
            (Content::Deck(Box::new(own)), notices)
        }
    };
    Ok(Reading {
        family,
        content,
        notices,
        is_preview: false,
    })
}

/// Исходный документ, в копию которого записываются правки.
pub struct Original {
    file: File,
    language: Language,
}

/// Готовый файл и то, что в нём осталось прежним.
pub type Saved = (Vec<u8>, Vec<Phrase>);

impl Original {
    pub fn open(bytes: Arc<[u8]>, limits: Limits, language: Language) -> Result<Self, IworkError> {
        let package = Package::open_archive(bytes, limits).map_err(|_| IworkError::Damaged)?;
        let file = File::open(package)?;
        Ok(Self { file, language })
    }

    /// Документ Pages. `before` и `after` — исходный и нынешний текст, записанные
    /// в DOCX и прочитанные одинаково: так видны только правки человека.
    pub fn write_text(&self, before: Manuscript, after: &Manuscript) -> Result<Saved, IworkError> {
        edit::write_text(&self.file, before, after)
    }

    /// Таблицы Numbers. Обе книги прочитаны из XLSX.
    pub fn write_book(&self, before: &Ledger, after: &Ledger) -> Result<Saved, IworkError> {
        edit::write_book(&self.file, self.language, before, after)
    }

    /// Презентация Keynote. `before` — заново открытый исходник.
    pub fn write_deck(
        &self,
        before: &Presentation,
        after: &Presentation,
    ) -> Result<Saved, IworkError> {
        edit::write_deck(&self.file, before, after)
    }
}
