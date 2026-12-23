//! Части примечаний и их объявления.

use ro_opc::{Package, ns};

use super::{COMPATIBILITY, WORD_2010};
use crate::DocxError;

/// Часть, связанная с документом.
pub(crate) struct Part {
    /// Окончание имени отношения, типа и файла.
    pub name: &'static str,
    /// Начало типа отношения.
    relation: &'static str,
    pub namespace: &'static str,
    prefix: &'static str,
}

pub(crate) const COMMENTS: Part = Part {
    name: "comments",
    relation: ns::REL,
    namespace: ns::WORD,
    prefix: "w",
};

/// Ответы и отметки о решении.
pub(crate) const EXTENDED: Part = Part {
    name: "commentsExtended",
    relation: "http://schemas.microsoft.com/office/2011/relationships",
    namespace: "http://schemas.microsoft.com/office/word/2012/wordml",
    prefix: "w15",
};

/// Постоянные номера примечаний.
pub(crate) const IDS: Part = Part {
    name: "commentsIds",
    relation: "http://schemas.microsoft.com/office/2016/09/relationships",
    namespace: "http://schemas.microsoft.com/office/word/2016/wordml/cid",
    prefix: "w16cid",
};

/// Время по UTC.
pub(crate) const EXTENSIBLE: Part = Part {
    name: "commentsExtensible",
    relation: "http://schemas.microsoft.com/office/2018/08/relationships",
    namespace: "http://schemas.microsoft.com/office/word/2018/wordml/cex",
    prefix: "w16cex",
};

impl Part {
    /// Имя части, если она есть в файле.
    pub fn find(&self, package: &Package, main: &str) -> Result<Option<String>, DocxError> {
        let name = package.related(main, self.name)?;
        Ok(name.filter(|name| package.contains(name)))
    }

    /// Имя части. Без неё создаёт пустую.
    pub fn open(&self, package: &mut Package, main: &str) -> Result<String, DocxError> {
        if let Some(name) = self.find(package, main)? {
            return Ok(name);
        }
        let list = self.name;
        let name = (0..)
            .map(|index| match index {
                0 => format!("word/{list}.xml"),
                _ => format!("word/{list}{index}.xml"),
            })
            .find(|name| !package.contains(name))
            .unwrap_or_default();
        let p = self.prefix;
        let item = match self.name {
            "commentsExtended" => "commentsEx",
            known => known,
        };
        // Номера абзацев примечаний — расширение 2010 года.
        let extra = match self.name {
            "comments" => format!(
                " xmlns:w14=\"{WORD_2010}\" xmlns:mc=\"{COMPATIBILITY}\" mc:Ignorable=\"w14\""
            ),
            _ => String::new(),
        };
        let xml = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<{p}:{item} xmlns:{p}=\"{}\"{extra}></{p}:{item}>",
            self.namespace
        );
        let kind =
            format!("application/vnd.openxmlformats-officedocument.wordprocessingml.{list}+xml");
        package.add_part(&name, &kind, xml.into_bytes())?;
        package.add_relationship(main, &format!("{}/{list}", self.relation), &name)?;
        Ok(name)
    }
}
