//! Проект целиком.

use std::sync::Arc;

use ro_i18n::Phrase;

use crate::{Form, Module};

/// Проект VBA документа.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Project {
    pub name: String,
    pub description: String,
    /// Условные константы: `DEBUG = 1 : TRACE = 0`.
    pub constants: String,
    /// Кодовая страница, в которой записаны тексты.
    pub code_page: u16,
    /// В порядке файла.
    pub modules: Vec<Module>,
    pub references: Vec<Reference>,
    pub protection: Protection,
    /// Проект есть, но прочитать его не удалось.
    pub is_damaged: bool,
    /// Исходный составной файл проекта. Из него берётся то, чего модель не
    /// хранит: внешний вид форм и их рисунки.
    pub source: Arc<[u8]>,
}

/// Ограничения, которые поставил автор проекта. Это не шифрование: код лежит
/// в файле открыто.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Protection {
    /// Просмотр в редакторе закрыт паролем.
    pub is_locked: bool,
    /// Проект не показывается в списке редактора.
    pub is_hidden: bool,
}

impl Protection {
    /// Менять такой проект нельзя, пока автор не снимет защиту.
    pub fn is_closed(self) -> bool {
        self.is_locked || self.is_hidden
    }
}

/// Библиотека, элемент управления или другой проект, на который ссылается код.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Reference {
    pub name: String,
    pub kind: ReferenceKind,
    /// Понятное название из библиотеки.
    pub title: String,
    /// Файл библиотеки или проекта. Программа к нему не обращается.
    pub path: String,
    /// Номер версии: `2.8`.
    pub version: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ReferenceKind {
    #[default]
    Library,
    Control,
    Project,
}

impl ReferenceKind {
    pub fn id(self) -> &'static str {
        match self {
            Self::Library => "library",
            Self::Control => "control",
            Self::Project => "project",
        }
    }

    pub fn name(self) -> Phrase {
        match self {
            Self::Library => Phrase::new("Библиотека", "Library"),
            Self::Control => Phrase::new("Элементы управления", "Controls"),
            Self::Project => Phrase::new("Другой проект", "Another project"),
        }
    }
}

impl Project {
    /// Проект, который не удалось прочитать. В файле он остаётся прежним.
    pub fn damaged(source: Arc<[u8]>) -> Self {
        Self {
            is_damaged: true,
            source,
            ..Self::default()
        }
    }

    /// Модуль по имени. Регистр в VBA не различается.
    pub fn module(&self, name: &str) -> Option<&Module> {
        let wanted = name.to_lowercase();
        let mut modules = self.modules.iter();
        modules.find(|module| module.name.to_lowercase() == wanted)
    }

    pub fn forms(&self) -> impl Iterator<Item = (&Module, &Form)> {
        let modules = self.modules.iter();
        modules.filter_map(|module| Some((module, module.form.as_ref()?)))
    }

    /// Есть ли в проекте хотя бы одна строка кода.
    pub fn has_code(&self) -> bool {
        self.modules.iter().any(Module::has_code)
    }
}

/// Дошёл ли проект до файла: оба пусты или говорят одно и то же.
pub fn says_same(one: Option<&Arc<Project>>, other: Option<&Arc<Project>>) -> bool {
    match (one, other) {
        (Some(one), Some(other)) => one.says_same(other),
        (one, other) => one.is_none() && other.is_none(),
    }
}
