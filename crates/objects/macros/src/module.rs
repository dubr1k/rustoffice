//! Модуль проекта.

use ro_i18n::Phrase;

use crate::Form;

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Module {
    pub name: String,
    pub description: String,
    pub kind: ModuleKind,
    /// Служебные строки `Attribute` в начале. Редактор их не показывает.
    pub header: String,
    /// Код без служебных строк, строки разделены `\n`.
    pub code: String,
    /// Модуль не виден другим проектам.
    pub is_private: bool,
    pub is_read_only: bool,
    /// Код прочитан не полностью.
    pub is_damaged: bool,
    /// Имя потока в исходном файле. У нового модуля пусто.
    pub stream: String,
    /// Внешний вид, если модуль — форма.
    pub form: Option<Form>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ModuleKind {
    /// Обычный модуль с процедурами.
    #[default]
    Procedural,
    /// Код документа, листа, книги или слайда.
    Document,
    Class,
    Form,
}

impl ModuleKind {
    pub fn id(self) -> &'static str {
        match self {
            Self::Procedural => "module",
            Self::Document => "document",
            Self::Class => "class",
            Self::Form => "form",
        }
    }

    pub fn name(self) -> Phrase {
        match self {
            Self::Procedural => Phrase::new("Модули", "Modules"),
            Self::Document => Phrase::new("Объекты документа", "Document objects"),
            Self::Class => Phrase::new("Модули классов", "Class modules"),
            Self::Form => Phrase::new("Формы", "Forms"),
        }
    }
}

impl Module {
    /// Число строк кода.
    pub fn lines(&self) -> usize {
        self.code.lines().count()
    }

    /// Есть ли в модуле что-нибудь, кроме пустых строк и `Option`.
    pub fn has_code(&self) -> bool {
        self.code.lines().map(str::trim).any(|line| {
            let word = line.split_whitespace().next().unwrap_or_default();
            !line.is_empty() && !word.eq_ignore_ascii_case("option")
        })
    }
}
