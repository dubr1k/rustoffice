//! Колонтитулы — отдельные части пакета. Читаются и правятся так же, как
//! текст документа.

use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use ro_codecs::xml::{NodeId, XmlTree, escape_attribute};
use ro_i18n::Phrase;
use ro_opc::{Package, Relationship, ns};
use ro_writer::{Band, Document, PageSetup, Section, Story};

use crate::read::body;
use crate::read::links::Links;
use crate::read::styles::{Styles, Theme};
use crate::section::Changed;
use crate::source::{Source, SourceStory};
use crate::{DocxError, write};

fn kind(index: usize) -> (&'static str, &'static str) {
    let name = match index % 2 {
        0 => "header",
        _ => "footer",
    };
    let variant = match index / 2 {
        0 => "default",
        1 => "first",
        _ => "even",
    };
    (name, variant)
}

pub fn reference(tree: &XmlTree, sec: NodeId, index: usize) -> Option<NodeId> {
    let (name, variant) = kind(index);
    tree.children_named(sec, ns::WORD, &format!("{name}Reference"))
        .find(|&n| tree.attribute_ns(n, ns::WORD, "type").as_deref() == Some(variant))
}

/// Имя ссылки среди частей раздела.
pub fn key(index: usize) -> String {
    let (name, variant) = kind(index);
    format!("{name}Reference:{variant}")
}

/// Ссылка раздела на колонтитул.
pub fn link(index: usize, id: &str) -> String {
    let (name, variant) = kind(index);
    format!(
        "<w:{name}Reference xmlns:w=\"{}\" xmlns:r=\"{}\" w:type=\"{variant}\" r:id=\"{}\"/>",
        ns::WORD,
        ns::REL,
        escape_attribute(id)
    )
}

/// Читает колонтитулы. Одна часть может служить нескольким разделам.
pub struct Reader<'a> {
    pub package: &'a Package,
    pub relationships: &'a [Relationship],
    pub theme: &'a Theme,
    pub styles: &'a Styles,
    pub stories: BTreeMap<Arc<str>, SourceStory>,
    pub notices: Vec<Phrase>,
}

impl Reader<'_> {
    /// Колонтитул по номеру связи. Нечитаемый остаётся защищённым.
    pub fn band(&mut self, id: &str, index: usize) -> Band {
        let known = |relationship: &&Relationship| {
            let is_same = relationship.id == id && relationship.is_kind(kind(index).0);
            is_same && !relationship.is_external()
        };
        let target = self.relationships.iter().find(known);
        let Some(target) = target.map(|known| known.target.as_str()) else {
            return Band {
                is_protected: true,
                // Части нет, от ссылки остаётся её номер.
                origin: Some(format!("#{id}").into()),
                ..Band::default()
            };
        };
        if !self.stories.contains_key(target)
            && let Ok(body) = read(self.package, target, self.theme, self.styles)
        {
            self.notices.extend(body.notices);
            let story = SourceStory {
                source: body.source,
                story: Arc::new(Story::new(body.paragraphs, body.tables)),
            };
            self.stories.insert(target.into(), story);
        }
        let known = self.stories.get(target);
        Band {
            story: known.map_or_else(Default::default, |known| Arc::clone(&known.story)),
            is_protected: known.is_none(),
            origin: Some(target.into()),
        }
    }
}

fn read(
    package: &Package,
    part: &str,
    theme: &Theme,
    styles: &Styles,
) -> Result<body::Body, DocxError> {
    let links = Links::read(package, part, &theme.shapes)?;
    let none = crate::comments::Discussion::default();
    body::read(package.xml(part)?, &links, theme, styles, &none)
}

/// Записывает изменившиеся колонтитулы.
pub struct Parts<'a> {
    main: &'a str,
    source: &'a Source,
    document: &'a Document,
    /// Части, которые нужны в прежнем виде или уже изменены.
    taken: HashSet<Arc<str>>,
    /// Готовые части: что записано и под каким именем.
    written: Vec<(Band, String)>,
}

impl<'a> Parts<'a> {
    pub fn new(main: &'a str, source: &'a Source, document: &'a Document) -> Self {
        let bands = document.sections().flat_map(|(_, section)| &section.bands);
        let kept = bands.flatten().filter_map(|band| {
            let origin = band.origin.as_ref()?;
            let known = source.stories.get(origin)?;
            (known.story == band.story).then(|| Arc::clone(origin))
        });
        Self {
            main,
            source,
            document,
            taken: kept.collect(),
            written: Vec::new(),
        }
    }

    /// Номер связи с колонтитулом. Изменившийся сначала записывается.
    pub fn write(
        &mut self,
        package: &mut Package,
        index: usize,
        band: &Band,
    ) -> Result<String, DocxError> {
        let origin = band.origin.as_ref();
        if let Some(id) = origin.and_then(|origin| origin.strip_prefix('#')) {
            return Ok(id.to_owned());
        }
        let known = origin.and_then(|origin| self.source.stories.get(origin));
        let is_same = known.is_some_and(|known| known.story == band.story);
        if let Some(origin) = origin.filter(|_| is_same || band.is_protected) {
            return self.relate(package, index, origin);
        }
        // Раздел без своей части мог получить копию соседнего.
        let mut written = self.written.iter();
        if let Some((_, part)) = written.find(|(other, _)| origin.is_some() && other == band) {
            let part = part.clone();
            return self.relate(package, index, &part);
        }
        let part = match origin.filter(|_| known.is_some()) {
            Some(origin) if self.taken.insert(Arc::clone(origin)) => origin.to_string(),
            Some(origin) => {
                let copy = free(package, index);
                package.duplicate(origin, &copy)?;
                copy
            }
            None => create(package, index)?,
        };
        self.fill(package, &part, known, band)?;
        self.written.push((band.clone(), part.clone()));
        self.relate(package, index, &part)
    }

    /// Переносит изменения в часть пакета.
    fn fill(
        &self,
        package: &mut Package,
        part: &str,
        known: Option<&SourceStory>,
        band: &Band,
    ) -> Result<(), DocxError> {
        let document = self.document.band_document(band, PageSetup::default());
        let again = |package: &Package| -> Result<Source, DocxError> {
            Ok(read(package, part, &Theme::default(), &Styles::default())?.source)
        };
        let mut fresh;
        let source = match known {
            Some(known) => &known.source,
            None => {
                fresh = again(package)?;
                &fresh
            }
        };
        let mut sizes = write::sizing::changes(source, &document)?;
        write::pictures::replace(package, part, source, &document, &mut sizes)?;
        write::charts::change(package, part, source, &document, &mut sizes)?;
        write::shapes::change(package, part, source, &document, &mut sizes)?;
        let source = if sizes.is_empty() {
            source
        } else {
            package.patch(part, sizes)?;
            fresh = again(package)?;
            &fresh
        };
        let pictures = write::pictures::prepare(package, part, &source.tree, &document)?;
        let links = write::links::prepare(package, part, &source.tree, &document)?;
        let sections = Changed::default();
        let patch = write::changes(source, &document, &pictures, &links, &sections)?;
        package.patch(part, patch)?;
        Ok(())
    }

    fn relate(&self, package: &mut Package, index: usize, part: &str) -> Result<String, DocxError> {
        let (name, _) = kind(index);
        let relationships = package.relationships(self.main)?;
        let mut own = relationships.iter().filter(|known| !known.is_external());
        if let Some(known) = own.find(|known| known.target == part && known.is_kind(name)) {
            return Ok(known.id.clone());
        }
        let kind = format!("{}/{name}", ns::REL);
        Ok(package.add_relationship(self.main, &kind, part)?)
    }
}

fn free(package: &Package, index: usize) -> String {
    let (name, _) = kind(index);
    let mut number = 1;
    loop {
        let path = format!("word/{name}{number}.xml");
        if !package.contains(&path) {
            return path;
        }
        number += 1;
    }
}

fn create(package: &mut Package, index: usize) -> Result<String, DocxError> {
    let (name, _) = kind(index);
    let tag = match index % 2 {
        0 => "hdr",
        _ => "ftr",
    };
    let part = free(package, index);
    let mime = format!("application/vnd.openxmlformats-officedocument.wordprocessingml.{name}+xml");
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:{tag} xmlns:w=\"{}\"><w:p></w:p></w:{tag}>",
        ns::WORD
    );
    package.add_part(&part, &mime, xml.into_bytes())?;
    Ok(part)
}

/// Есть ли колонтитул, который не удалось прочитать.
pub fn has_unread<'a>(mut sections: impl Iterator<Item = &'a Section>) -> bool {
    sections.any(|section| section.bands.iter().flatten().any(|band| band.is_protected))
}
