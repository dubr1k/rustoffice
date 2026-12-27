//! Разбор частей DOCX в модель Writer.

pub(crate) mod body;
pub(crate) mod borders;
mod fields;
pub(crate) mod grid;
pub(crate) mod inline;
pub(crate) mod links;
pub(crate) mod notes;
pub(crate) mod numbering;
pub(crate) mod properties;
pub(crate) mod shapes;
pub(crate) mod styles;
mod table_styles;

use ro_codecs::xml::{NodeId, XmlTree};
use ro_i18n::Phrase;
use ro_opc::{Package, ns};
use ro_writer::{Columns, Document, SectionStart};

use crate::DocxError;
use crate::source::Source;

pub(crate) struct Opened {
    pub document: Document,
    pub source: Source,
    /// Что сохраняется без изменений, но не показывается.
    pub notices: Vec<Phrase>,
}

/// Атрибут `w:имя`.
pub(crate) fn attribute(tree: &XmlTree, node: NodeId, name: &str) -> Option<String> {
    tree.attribute_ns(node, ns::WORD, name)
        .map(|value| value.into_owned())
}

/// Значение `w:val` дочернего элемента.
pub(crate) fn child_value(tree: &XmlTree, node: NodeId, name: &str) -> Option<String> {
    attribute(tree, tree.child(node, ns::WORD, name)?, "val")
}

/// Переключатель: отсутствие значения означает «включено».
pub(crate) fn toggle(tree: &XmlTree, node: NodeId, name: &str) -> Option<bool> {
    let child = tree.child(node, ns::WORD, name)?;
    Some(is_on(attribute(tree, child, "val").as_deref()))
}

pub(crate) fn is_on(value: Option<&str>) -> bool {
    !matches!(value, Some("0" | "false" | "off" | "none"))
}

/// Стили файла без остального содержимого.
pub(crate) fn read_styles(package: &Package, main: &str) -> Result<styles::Styles, DocxError> {
    let part = |kind: &str| -> Result<Option<XmlTree>, DocxError> {
        let name = package.related(main, kind)?;
        let name = name.filter(|name| package.contains(name));
        Ok(name.map(|name| package.xml(&name)).transpose()?)
    };
    let Some(tree) = part("styles")? else {
        return Ok(styles::Styles::default());
    };
    let numbering = part("numbering")?.map(|tree| numbering::read(&tree));
    let theme = styles::Theme::read(package, main)?;
    Ok(styles::read(&tree, &theme, &numbering.unwrap_or_default()))
}

pub(crate) fn read(package: &Package, main: &str) -> Result<Opened, DocxError> {
    let tree = package.xml(main)?;
    let theme = styles::Theme::read(package, main)?;
    let part = |kind: &str| -> Result<Option<XmlTree>, DocxError> {
        Ok(match package.related(main, kind)? {
            Some(name) if package.contains(&name) => Some(package.xml(&name)?),
            _ => None,
        })
    };
    let numbering = match part("numbering")? {
        Some(tree) => numbering::read(&tree),
        None => numbering::Definitions::default(),
    };
    let mut known = match part("styles")? {
        Some(tree) => styles::read(&tree, &theme, &numbering),
        None => styles::Styles::default(),
    };
    let links = links::Links::read(package, main, &theme.shapes)?;
    let discussion = crate::comments::read(package, main)?;
    let mut body = body::read(tree, &links, &theme, &known, &discussion)?;
    let mut bands = crate::bands::Reader {
        package,
        relationships: &links.relationships,
        theme: &theme,
        styles: &known,
        stories: Default::default(),
        notices: Vec::new(),
    };
    let source = &mut body.source;
    source.sections = crate::section::read(
        &mut bands,
        &source.tree,
        &mut body.paragraphs,
        &mut source.paragraphs,
    );
    source.stories = bands.stories;
    body.notices.extend(bands.notices);
    let shared = styles::shared(package, &links.relationships, &body.source)?;
    for style in &mut known.styles {
        style.is_shared = shared.contains(&style.id);
    }
    let mut notices = body.notices;
    section_notices(&body.source, &mut notices);
    let mut document = Document::from_paragraphs(body.paragraphs);
    document.styles = known.styles;
    document.default_style = known.default;
    document.style_base = known.base;
    document.reserved_styles = known.reserved;
    document.tables = body.tables;
    document.numbering = numbering.numbering;
    if let Some(last) = body.source.sections.last() {
        document.last_section = last.section.clone();
    }
    for (kind, note) in [
        ("footnotes", ro_writer::NoteKind::Footnote),
        ("endnotes", ro_writer::NoteKind::Endnote),
    ] {
        if let Some(tree) = part(kind)? {
            document.notes.extend(notes::read_notes(&tree, note));
            document.reserved_notes = document.reserved_notes.max(notes::reserved(&tree));
        }
    }
    body.source.comments = discussion
        .roots()
        .map(|(id, comment)| (id.to_owned(), comment))
        .collect();
    document.comments = discussion.comments;
    for comment in &mut document.comments {
        comment.paragraph = body.comments.get(&comment.thread.id()).copied();
    }
    let settings = part("settings")?;
    let mode = settings.as_ref().and_then(compatibility_mode);
    document.has_old_tables = mode.is_none_or(|mode| mode < 15);
    if let Some(tree) = settings {
        document.adds_paragraph_spacing = tree
            .child(tree.root(), ns::WORD, "compat")
            .and_then(|compat| toggle(&tree, compat, "doNotUseHTMLParagraphAutoSpacing"))
            .unwrap_or(false);
        document.has_even = toggle(&tree, tree.root(), "evenAndOddHeaders").unwrap_or(false);
        document.tracks_changes = toggle(&tree, tree.root(), "trackRevisions").unwrap_or(false);
        document.protection = crate::protection::read(&tree);
        if let Some(protection) = &document.protection {
            document.tracks_changes |= protection.mode == ro_writer::ProtectionMode::TrackedChanges;
        }
        document.tab_step = tree
            .child(tree.root(), ns::WORD, "defaultTabStop")
            .and_then(|step| properties::length(&tree, step, "val"))
            .filter(|step| (1..=ro_writer::TabStop::MAX).contains(step));
    }
    document.properties = ro_properties_format::read(package);
    document.macros = ro_vba::from_package(package, main);
    document.sources = crate::sources::read(package, main)?;
    document.theme = theme.shapes;
    document.renumber();
    Ok(Opened {
        document,
        source: body.source,
        notices,
    })
}

/// Версия Word, по правилам которой верстается документ. 15 — это Word 2013 и
/// все следующие.
fn compatibility_mode(tree: &XmlTree) -> Option<u32> {
    let compat = tree.child(tree.root(), ns::WORD, "compat")?;
    let mut known = tree.children_named(compat, ns::WORD, "compatSetting");
    let mode = known.find(|node| {
        tree.attribute_ns(*node, ns::WORD, "name")
            .is_some_and(|name| name == "compatibilityMode")
    })?;
    tree.attribute_ns(mode, ns::WORD, "val")?
        .trim()
        .parse()
        .ok()
}

/// Что в разделах показывается не так, как в Word.
fn section_notices(source: &Source, notices: &mut Vec<Phrase>) {
    let sections = source.sections.iter().map(|known| &known.section);
    if sections.clone().any(|s| s.columns.count > Columns::MAX) {
        notices.push(Phrase::new(
            "В разделе больше 12 колонок. В окне показаны первые 12, в файле остались все",
            "A section has more than 12 columns. The window shows 12, the file keeps them all",
        ));
    }
    if sections
        .clone()
        .any(|s| s.start == SectionStart::NextColumn)
    {
        notices.push(Phrase::new(
            "Раздел со следующей колонки показан с новой страницы",
            "A section that starts in the next column is shown on a new page",
        ));
    }
    if crate::bands::has_unread(sections) {
        notices.push(Phrase::new(
            "Часть колонтитулов не удалось прочитать. Они сохраняются без изменений",
            "Some headers or footers could not be read. They are kept as they are",
        ));
    }
}
