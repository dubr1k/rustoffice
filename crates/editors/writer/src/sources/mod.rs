//! Источники документа для ссылок и списка литературы.

mod apa;
mod author;
mod entry;
mod gost;

use std::collections::BTreeMap;

use ro_i18n::{Language, Phrase};

use crate::EditError;

pub use author::{Authors, Person};
pub use entry::Entry;

/// Вид источника. От него зависит запись в списке.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum SourceKind {
    #[default]
    Book,
    /// Глава или статья в книге.
    Section,
    Article,
    /// Статья в газете или популярном журнале.
    Magazine,
    Conference,
    Report,
    Site,
    /// Документ с сайта.
    Page,
    Other,
}

impl SourceKind {
    pub const ALL: [Self; 9] = [
        Self::Book,
        Self::Section,
        Self::Article,
        Self::Magazine,
        Self::Conference,
        Self::Report,
        Self::Site,
        Self::Page,
        Self::Other,
    ];

    pub fn title(self) -> Phrase {
        match self {
            Self::Book => Phrase::new("Книга", "Book"),
            Self::Section => Phrase::new("Раздел книги", "Book section"),
            Self::Article => Phrase::new("Статья в журнале", "Journal article"),
            Self::Magazine => Phrase::new("Статья в газете", "Newspaper article"),
            Self::Conference => Phrase::new("Материалы конференции", "Conference proceedings"),
            Self::Report => Phrase::new("Отчёт", "Report"),
            Self::Site => Phrase::new("Веб-сайт", "Website"),
            Self::Page => Phrase::new("Документ с сайта", "Document from a website"),
            Self::Other => Phrase::new("Другое", "Other"),
        }
    }

    /// Есть ли у источника издание, в котором он вышел.
    pub fn has_container(self) -> bool {
        !matches!(self, Self::Book | Self::Report | Self::Other)
    }

    fn is_online(self) -> bool {
        matches!(self, Self::Site | Self::Page)
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub enum SourceField {
    Title,
    /// Журнал, сборник, конференция или сайт.
    Container,
    Year,
    City,
    Publisher,
    Volume,
    Issue,
    Edition,
    Doi,
    Isbn,
    Pages,
    Url,
    /// Дата обращения: `2026-12-22`.
    Accessed,
}

impl SourceField {
    pub const ALL: [Self; 13] = [
        Self::Title,
        Self::Container,
        Self::Year,
        Self::City,
        Self::Publisher,
        Self::Volume,
        Self::Issue,
        Self::Edition,
        Self::Doi,
        Self::Isbn,
        Self::Pages,
        Self::Url,
        Self::Accessed,
    ];

    pub fn title(self) -> Phrase {
        match self {
            Self::Title => Phrase::new("Название", "Title"),
            Self::Container => Phrase::new("Издание или сайт", "Published in"),
            Self::Year => Phrase::new("Год", "Year"),
            Self::City => Phrase::new("Город", "City"),
            Self::Publisher => Phrase::new("Издательство", "Publisher"),
            Self::Volume => Phrase::new("Том", "Volume"),
            Self::Edition => Phrase::new("Номер издания", "Edition"),
            Self::Doi => Phrase::new("DOI", "DOI"),
            Self::Isbn => Phrase::new("ISBN или стандартный номер", "ISBN or standard number"),
            Self::Issue => Phrase::new("Номер", "Issue"),
            Self::Pages => Phrase::new("Страницы", "Pages"),
            Self::Url => Phrase::new("Адрес", "URL"),
            Self::Accessed => Phrase::new("Дата обращения", "Date accessed"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct Source {
    /// Имя, по которому на источник ссылаются поля.
    pub tag: String,
    pub kind: SourceKind,
    pub authors: Authors,
    pub values: BTreeMap<SourceField, String>,
}

/// Правила записи ссылок и списка.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum SourceStyle {
    Gost,
    Apa,
    /// Стиль, которого приложение не знает. Готовый текст остаётся прежним.
    Other,
}

impl SourceStyle {
    pub const CHOICES: [Self; 2] = [Self::Gost, Self::Apa];

    pub fn title(self) -> Phrase {
        match self {
            Self::Gost => Phrase::new("ГОСТ", "GOST"),
            Self::Apa => Phrase::new("APA", "APA"),
            Self::Other => Phrase::new("Стиль из файла", "Style from the file"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct Sources {
    /// `None` — в файле стиль не назван, решает язык документа.
    pub style: Option<SourceStyle>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cited_only: bool,
    pub items: Vec<Source>,
}

const MAX_VALUE: usize = 4096;
const MAX_TAG: usize = 100;
/// Столько источников хватает и диссертации.
const MAX_COUNT: usize = 10_000;

impl Source {
    /// Значение без пробелов по краям. Пустое, если его нет.
    pub fn get(&self, field: SourceField) -> &str {
        self.values.get(&field).map_or("", |value| value.trim())
    }

    pub fn set(&mut self, field: SourceField, value: &str) {
        match value.trim() {
            "" => drop(self.values.remove(&field)),
            value => drop(self.values.insert(field, value.to_owned())),
        }
    }

    /// Короткая строка для списка: автор, год и название.
    pub fn caption(&self) -> String {
        let authors = self.authors.to_string();
        let parts = [
            authors.trim_end_matches([',', ' ']),
            self.get(SourceField::Year),
            self.get(SourceField::Title),
        ];
        let parts = parts.into_iter().filter(|part| !part.is_empty());
        parts.collect::<Vec<_>>().join(", ")
    }

    /// Приводит значения к виду, в котором их вернёт файл: без лишних
    /// пробелов, дата обращения — `2026-12-22`.
    fn tidy(&mut self) {
        for value in self.values.values_mut() {
            *value = single_spaced(value);
        }
        self.values.retain(|_, value| !value.is_empty());
        if let Some(value) = self.values.get_mut(&SourceField::Accessed) {
            *value = iso_date(value).unwrap_or_else(|| single_spaced(&value.replace('-', " ")));
        }
        for person in &mut self.authors.people {
            for name in [&mut person.last, &mut person.first, &mut person.middle] {
                *name = single_spaced(name);
            }
        }
        let is_named = |own: &Person| *own != Person::default();
        self.authors.people.retain(is_named);
        self.authors.group = match self.authors.people.is_empty() {
            true => single_spaced(&self.authors.group),
            false => String::new(),
        };
    }

    fn check(&self) -> Result<(), EditError> {
        let authors = self.authors.to_string();
        let mut texts = self.values.values().chain([&authors]);
        let is_clean =
            texts.all(|text| text.len() <= MAX_VALUE && !text.contains(char::is_control));
        let is_named = !authors.is_empty() || !self.get(SourceField::Title).is_empty();
        match is_clean && is_named {
            true => Ok(()),
            false => Err(EditError::Structure(Phrase::new(
                "Источнику нужны автор или название, а значения не длиннее 4096 байт",
                "A source needs an author or a title, and values of up to 4096 bytes",
            ))),
        }
    }

    /// Имя нового источника. В файлах из других программ оно любое.
    fn check_tag(&self) -> Result<(), EditError> {
        let is_word = |symbol: char| symbol.is_alphanumeric() || "_-".contains(symbol);
        let length = self.tag.chars().count();
        match (1..=MAX_TAG).contains(&length) && self.tag.chars().all(is_word) {
            true => Ok(()),
            false => Err(EditError::Structure(Phrase::new(
                "Имя источника состоит из букв, цифр, дефисов и подчёркиваний",
                "A source tag has letters, digits, hyphens and underscores",
            ))),
        }
    }
}

fn single_spaced(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Дата из записи `2026-12-22`, `2026-5-7` или `22.12.2026`.
fn iso_date(text: &str) -> Option<String> {
    let parts: Vec<&str> = match text.contains('.') {
        true => text.split('.').rev().collect(),
        false => text.split('-').collect(),
    };
    let [year, month, day] = parts.as_slice() else {
        return None;
    };
    let number = |text: &str, most: u8| {
        let value = text.trim().parse::<u8>().ok();
        value.filter(|value| (1..=most).contains(value))
    };
    let year = year.trim();
    let is_year = year.len() == 4 && year.bytes().all(|symbol| symbol.is_ascii_digit());
    let (month, day) = (number(month, 12)?, number(day, 31)?);
    is_year.then(|| format!("{year}-{month:02}-{day:02}"))
}

impl Sources {
    /// Имена источников Word сравнивает без учёта регистра.
    pub fn find(&self, tag: &str) -> Option<&Source> {
        let tag = tag.to_lowercase();
        self.items.iter().find(|own| own.tag.to_lowercase() == tag)
    }

    /// Стиль, которым пишется список.
    pub fn style(&self, language: Language) -> SourceStyle {
        self.style.unwrap_or(match language {
            Language::Russian => SourceStyle::Gost,
            _ => SourceStyle::Apa,
        })
    }

    /// Имя нового источника, как у Word: «Ива20».
    pub fn free_tag(&self, source: &Source) -> String {
        let authors = source.authors.to_string();
        let name = match authors.is_empty() {
            true => source.get(SourceField::Title),
            false => &authors,
        };
        let letters = name.chars().filter(|symbol| symbol.is_alphanumeric());
        let year: Vec<char> = source.get(SourceField::Year).chars().collect();
        let year = year[year.len().saturating_sub(2)..].iter();
        let year = year.filter(|symbol| symbol.is_ascii_digit());
        let base: String = letters.take(3).chain(year.copied()).collect();
        let base = if base.is_empty() { "src".into() } else { base };
        let mut names = std::iter::once(base.clone()).chain((1..).map(|n| format!("{base}{n}")));
        names.find(|name| self.find(name).is_none()).unwrap_or(base)
    }

    /// Заменяет источник с этим именем или добавляет новый.
    pub(crate) fn put(&mut self, mut source: Source) -> Result<(), EditError> {
        source.tidy();
        source.check()?;
        let tag = source.tag.to_lowercase();
        let mut known = self.items.iter();
        match known.position(|own| own.tag.to_lowercase() == tag) {
            Some(at) => {
                let tag = std::mem::take(&mut self.items[at].tag);
                self.items[at] = Source { tag, ..source };
            }
            None if self.items.len() >= MAX_COUNT => {
                return Err(EditError::Structure(Phrase::new(
                    "В документе уже 10 000 источников",
                    "The document already has 10,000 sources",
                )));
            }
            None => {
                source.check_tag()?;
                self.items.push(source);
            }
        }
        Ok(())
    }
}

/// Уточнения одной ссылки.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Citation {
    pub pages: String,
    pub hides_author: bool,
    pub hides_year: bool,
    pub hides_title: bool,
}

/// Текст ссылки без скобок. `None` — стиль неизвестен.
pub(crate) fn cite(
    style: SourceStyle,
    language: Language,
    source: &Source,
    citation: &Citation,
) -> Option<String> {
    let name = match style {
        SourceStyle::Gost => gost::name(&source.authors, language),
        SourceStyle::Apa => apa::name(&source.authors, language),
        SourceStyle::Other => return None,
    };
    let title = source.get(SourceField::Title);
    let mut parts = Vec::new();
    // Без автора источник узнают по названию.
    if !name.is_empty() && !citation.hides_author {
        parts.push(name);
    } else if name.is_empty() && !citation.hides_title && !title.is_empty() {
        parts.push(title.to_owned());
    }
    let year = source.get(SourceField::Year);
    if !year.is_empty() && !citation.hides_year {
        parts.push(year.to_owned());
    }
    if !citation.pages.is_empty() {
        let sign = match style {
            SourceStyle::Gost => language.pick("с.", "p."),
            _ if citation.pages.contains(['-', '–', ',']) => "pp.",
            _ => "p.",
        };
        parts.push(format!("{sign} {}", citation.pages));
    }
    Some(parts.join(", "))
}

/// Записи списка по алфавиту. `None` — стиль неизвестен.
pub(crate) fn list(sources: &Sources, language: Language) -> Option<Vec<Entry>> {
    let style = sources.style(language);
    let write = match style {
        SourceStyle::Gost => gost::entry,
        SourceStyle::Apa => apa::entry,
        SourceStyle::Other => return None,
    };
    let mut entries: Vec<Entry> = sources
        .items
        .iter()
        .map(|source| {
            let mut entry = write(source, language);
            for (field, label) in [
                (SourceField::Edition, language.pick("Изд.", "Ed.")),
                (SourceField::Isbn, "ISBN"),
                (SourceField::Doi, "DOI"),
            ] {
                let value = source.get(field);
                if !value.is_empty() {
                    let label = if field == SourceField::Isbn {
                        let compact = value.replace([' ', '-'], "");
                        if matches!(compact.len(), 10 | 13)
                            && compact.chars().all(|c| c.is_ascii_digit() || c == 'X')
                        {
                            label
                        } else {
                            ""
                        }
                    } else {
                        label
                    };
                    entry.add(". ", &format!("{label} {value}"), false);
                }
            }
            entry
        })
        .collect();
    entries.sort_by_cached_key(|entry| {
        let text = entry.text().to_lowercase().replace('ё', "е");
        let first = text.chars().find(|symbol| symbol.is_alphanumeric());
        // В списке по ГОСТ кириллица стоит раньше латиницы.
        let is_late = style == SourceStyle::Gost && first.is_some_and(|symbol| symbol.is_ascii());
        (is_late, text)
    });
    Some(entries)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn article() -> Source {
        let mut source = Source {
            tag: "Ива20".into(),
            kind: SourceKind::Article,
            authors: Authors::parse("Иванов И. И.; Петров, Пётр"),
            ..Source::default()
        };
        for (field, value) in [
            (SourceField::Title, "О складах"),
            (SourceField::Container, "Логистика"),
            (SourceField::Year, "2020"),
            (SourceField::Volume, "5"),
            (SourceField::Issue, "2"),
            (SourceField::Pages, "10-15"),
        ] {
            source.set(field, value);
        }
        source
    }

    #[test]
    fn styles_write_the_same_article_differently() {
        let source = article();
        let russian = Language::Russian;
        assert_eq!(
            gost::entry(&source, russian).text(),
            "Иванов И. И., Петров П. О складах // Логистика. — 2020. — Т. 5, № 2. — С. 10–15."
        );
        assert_eq!(
            apa::entry(&source, Language::English).text(),
            "Иванов, И. И., & Петров, П. (2020). О складах. Логистика, 5(2), 10–15."
        );
        let citation = Citation {
            pages: "12".into(),
            ..Citation::default()
        };
        let cited = |style, language| cite(style, language, &source, &citation).unwrap();
        assert_eq!(
            cited(SourceStyle::Gost, russian),
            "Иванов, Петров, 2020, с. 12"
        );
        assert_eq!(
            cited(SourceStyle::Apa, Language::English),
            "Иванов & Петров, 2020, p. 12"
        );
    }

    #[test]
    fn a_new_source_gets_a_free_tag() {
        let mut sources = Sources::default();
        assert_eq!(sources.free_tag(&article()), "Ива20");
        sources.put(article()).unwrap();
        assert_eq!(sources.free_tag(&article()), "Ива201");
        assert!(sources.put(Source::default()).is_err());
        assert_eq!(iso_date("7.5.2026").as_deref(), Some("2026-05-07"));
    }
}
