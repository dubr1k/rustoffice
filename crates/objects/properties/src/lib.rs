//! Свойства документа, одинаковые для DOCX, XLSX, PPTX и PDF.
//!
//! Они описывают файл, а не его содержимое, и часто раскрывают автора,
//! организацию и историю правки.

use std::collections::BTreeMap;

use ro_i18n::Phrase;

/// Свойство, которое можно изменить.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum Property {
    Title,
    Subject,
    Author,
    Keywords,
    Description,
    Category,
    Manager,
    Company,
    /// Кто сохранил файл последним.
    LastAuthor,
}

impl Property {
    /// Свойства файлов Office.
    pub const OFFICE: &'static [Self] = &[
        Self::Title,
        Self::Subject,
        Self::Author,
        Self::Keywords,
        Self::Description,
        Self::Category,
        Self::Manager,
        Self::Company,
        Self::LastAuthor,
    ];
    /// Свойства, для которых в PDF есть место.
    pub const PDF: &'static [Self] = &[Self::Title, Self::Subject, Self::Author, Self::Keywords];

    /// Имя в запросах CLI и MCP.
    pub fn id(self) -> &'static str {
        match self {
            Self::Title => "title",
            Self::Subject => "subject",
            Self::Author => "author",
            Self::Keywords => "keywords",
            Self::Description => "description",
            Self::Category => "category",
            Self::Manager => "manager",
            Self::Company => "company",
            Self::LastAuthor => "last_author",
        }
    }

    pub fn name(self) -> Phrase {
        match self {
            Self::Title => Phrase::new("Название", "Title"),
            Self::Subject => Phrase::new("Тема", "Subject"),
            Self::Author => Phrase::new("Автор", "Author"),
            Self::Keywords => Phrase::new("Ключевые слова", "Keywords"),
            Self::Description => Phrase::new("Описание", "Description"),
            Self::Category => Phrase::new("Категория", "Category"),
            Self::Manager => Phrase::new("Руководитель", "Manager"),
            Self::Company => Phrase::new("Организация", "Company"),
            Self::LastAuthor => Phrase::new("Кто изменил", "Last modified by"),
        }
    }
}

/// Свойства одного документа.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Properties {
    /// Пустых значений здесь нет.
    texts: BTreeMap<Property, String>,
    /// Даты в записи ISO 8601, как в файле. Пустая строка — даты нет.
    pub created: String,
    pub modified: String,
    /// Чем и как создан файл: программа, шаблон, время правки. Имя в файле и
    /// значение.
    pub technical: Vec<(String, String)>,
    /// Свойства, добавленные человеком или системой документооборота.
    pub custom: Vec<(String, String)>,
    /// В файле лежит картинка первой страницы.
    pub has_thumbnail: bool,
}

impl Properties {
    /// Значение свойства. Незаданное — пустая строка.
    pub fn get(&self, property: Property) -> &str {
        self.texts.get(&property).map_or("", String::as_str)
    }

    /// Пустое значение убирает свойство. Управляющие символы в файл не
    /// попадают.
    pub fn set(&mut self, property: Property, value: &str) {
        let value = clean(value);
        match value.is_empty() {
            true => drop(self.texts.remove(&property)),
            false => drop(self.texts.insert(property, value)),
        }
    }

    /// Добавляет своё свойство. Безымянное сохранить негде.
    pub fn add_custom(&mut self, name: &str, value: &str) {
        let name = clean(name).replace(['\n', '\t'], " ");
        if !name.is_empty() {
            self.custom.push((name, clean(value)));
        }
    }

    /// Заданные свойства по порядку.
    pub fn texts(&self) -> impl Iterator<Item = (Property, &str)> {
        let texts = self.texts.iter();
        texts.map(|(property, value)| (*property, value.as_str()))
    }

    /// Есть ли в файле хоть какие-то сведения о нём.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Сколько сведений о файле хранится.
    pub fn len(&self) -> usize {
        let dates = [&self.created, &self.modified];
        self.texts.len()
            + dates.iter().filter(|date| !date.is_empty()).count()
            + self.technical.len()
            + self.custom.len()
            + usize::from(self.has_thumbnail)
    }

    /// Пропало ли или изменилось что-нибудь из прежних сведений. Тогда старое
    /// значение не должно остаться в файле.
    pub fn loses(&self, before: &Self) -> bool {
        let is_lost = |own: &[(String, String)], old: &[(String, String)]| {
            old.iter().any(|known| !own.contains(known))
        };
        before
            .texts()
            .any(|(property, value)| self.get(property) != value)
            || !before.created.is_empty() && self.created != before.created
            || !before.modified.is_empty() && self.modified != before.modified
            || is_lost(&self.technical, &before.technical)
            || is_lost(&self.custom, &before.custom)
            || before.has_thumbnail && !self.has_thumbnail
    }
}

/// Значение без управляющих символов и пробелов по краям: в таком виде его
/// возвращает любой формат.
fn clean(value: &str) -> String {
    let value = value.replace("\r\n", "\n");
    let is_allowed = |symbol: &char| !symbol.is_control() || matches!(symbol, '\n' | '\t');
    let value: String = value.chars().filter(is_allowed).collect();
    value.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_and_lost_values_are_noticed() {
        let mut known = Properties::default();
        known.set(Property::Author, " Анна\u{0}\r\nОрлова ");
        assert_eq!(known.get(Property::Author), "Анна\nОрлова");
        let mut next = known.clone();
        next.set(Property::Title, "Отчёт");
        assert!(!next.loses(&known));
        next.set(Property::Author, "  ");
        assert!(next.loses(&known));
        next.set(Property::Title, "");
        assert!(next.is_empty());
    }
}
