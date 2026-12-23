//! Новые списки. Определения файла не меняются, свои добавляются к ним.

use std::collections::BTreeSet;

use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree, escape_attribute};
use ro_opc::{Package, ns};
use ro_writer::{Document, List, ListLevel, NumberStyle};

use crate::DocxError;
use crate::read::{attribute, numbering};

const TYPE: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml";

pub(crate) fn prepare(
    package: &mut Package,
    main: &str,
    document: &Document,
) -> Result<(), DocxError> {
    let wanted = used(document);
    let known = package
        .related(main, "numbering")?
        .filter(|name| package.contains(name));
    let name = match known {
        Some(name) => name,
        None if wanted.is_empty() => return Ok(()),
        None => create(package, main)?,
    };
    let tree = package.xml(&name)?;
    let original = numbering::read(&tree).numbering;
    let mut added: Vec<(&str, &List)> = wanted
        .into_iter()
        .filter(|id| !original.lists.contains_key(*id))
        .filter_map(|id| Some((id, document.numbering.lists.get(id)?)))
        .collect();
    if added.is_empty() {
        return Ok(());
    }
    added.sort_by_key(|(id, _)| id.parse::<u32>().unwrap_or(u32::MAX));

    let root = tree.root();
    let p = tree.prefix(root);
    let mut written = original.definitions.clone();
    let (mut definitions, mut lists) = (String::new(), String::new());
    for (id, list) in added {
        if written.insert(list.definition.clone()) {
            definitions.push_str(&definition(p, list));
        }
        let base = base(&tree, &original, list);
        lists.push_str(&number(&tree, p, id, list, base));
    }
    let children: Vec<NodeId> = tree.elements(root).collect();
    let of = |name: &str| {
        let mut found = children
            .iter()
            .filter(|node| tree.is(**node, ns::WORD, name));
        (found.next().copied(), found.next_back().copied())
    };
    let end = match of("numIdMacAtCleanup").0 {
        Some(node) => tree.span(node).start,
        None => {
            let inner = tree.inner(root);
            inner
                .ok_or_else(|| DocxError::NotDocument(name.clone()))?
                .end
        }
    };
    let mut patch = Patch::new();
    match of("num") {
        (Some(first), last) => {
            // Определения по схеме стоят раньше списков.
            let start = tree.span(first).start;
            patch.replace(start..start, definitions);
            let end = tree.span(last.unwrap_or(first)).end;
            patch.replace(end..end, lists);
        }
        (None, _) => patch.replace(end..end, definitions + &lists),
    }
    package.patch(&name, patch)?;
    Ok(())
}

/// Списки, на которые ссылаются абзацы и стили.
pub(crate) fn used(document: &Document) -> BTreeSet<&str> {
    let paragraphs = document
        .paragraphs()
        .iter()
        .chain(document.hidden_paragraphs());
    let marks = paragraphs.filter_map(|paragraph| paragraph.list.as_ref());
    let styles = document.styles.iter();
    let styles = styles.filter_map(|style| style.list.as_ref());
    marks
        .map(|mark| mark.list.as_str())
        .chain(styles.map(|(list, _)| list.as_str()))
        .collect()
}

fn create(package: &mut Package, main: &str) -> Result<String, DocxError> {
    let name = (0..)
        .map(|index| match index {
            0 => "word/numbering.xml".to_owned(),
            _ => format!("word/numbering{index}.xml"),
        })
        .find(|name| !package.contains(name))
        .unwrap_or_default();
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:numbering xmlns:w=\"{}\"></w:numbering>",
        ns::WORD
    );
    package.add_part(&name, TYPE, xml.into_bytes())?;
    package.add_relationship(main, &format!("{}/numbering", ns::REL), &name)?;
    Ok(name)
}

/// Список файла с теми же уровнями. Уровни, которые он задаёт сам, переходят в
/// новый вместе со шрифтом маркера и остальными свойствами.
fn base(tree: &XmlTree, original: &ro_writer::Numbering, list: &List) -> Option<NodeId> {
    let same = |known: &List| known.definition == list.definition && known.levels == list.levels;
    let mut nodes = tree.children_named(tree.root(), ns::WORD, "num");
    nodes.find(|node| {
        let id = attribute(tree, *node, "numId");
        let known = id.and_then(|id| original.lists.get(&id));
        known.is_some_and(same)
    })
}

fn number(tree: &XmlTree, p: &str, id: &str, list: &List, base: Option<NodeId>) -> String {
    let own = |level: u8| {
        let node = base?;
        let mut overrides = tree.children_named(node, ns::WORD, "lvlOverride");
        let found = overrides.find(|node| {
            let known = attribute(tree, *node, "ilvl");
            known.is_some_and(|known| known.parse() == Ok(level))
        });
        Some(tree.raw(tree.child(found?, ns::WORD, "lvl")?))
    };
    let mut xml = format!(
        "<{p}num {p}numId=\"{}\"><{p}abstractNumId {p}val=\"{}\"/>",
        escape_attribute(id),
        escape_attribute(&list.definition)
    );
    for level in 0..list.levels.len() as u8 {
        let mut starts = list.restarts.iter();
        let start = starts
            .find(|(known, _)| *known == level)
            .map(|(_, start)| format!("<{p}startOverride {p}val=\"{start}\"/>"));
        let own = own(level);
        if start.is_some() || own.is_some() {
            xml.push_str(&format!(
                "<{p}lvlOverride {p}ilvl=\"{level}\">{}{}</{p}lvlOverride>",
                start.unwrap_or_default(),
                own.unwrap_or_default()
            ));
        }
    }
    xml.push_str(&format!("</{p}num>"));
    xml
}

fn definition(p: &str, list: &List) -> String {
    let is_nested = |level: &ListLevel| level.pattern.matches('%').count() > 1;
    let kind = match list.levels.iter().any(is_nested) {
        true => "multilevel",
        false => "hybridMultilevel",
    };
    let levels = list.levels.iter().enumerate();
    let levels: String = levels
        .map(|(at, level)| {
            let mut linked = list.linked.iter();
            let style = linked.find(|(known, _)| usize::from(*known) == at);
            level_xml(p, at, level, style.map(|(_, style)| style.as_str()))
        })
        .collect();
    format!(
        "<{p}abstractNum {p}abstractNumId=\"{}\"><{p}multiLevelType {p}val=\"{kind}\"/>{levels}</{p}abstractNum>",
        escape_attribute(&list.definition)
    )
}

fn level_xml(p: &str, at: usize, level: &ListLevel, linked: Option<&str>) -> String {
    let style = match level.style {
        NumberStyle::Decimal => "decimal",
        NumberStyle::DecimalZero => "decimalZero",
        NumberStyle::LowerLetter => "lowerLetter",
        NumberStyle::UpperLetter => "upperLetter",
        NumberStyle::LowerRoman => "lowerRoman",
        NumberStyle::UpperRoman => "upperRoman",
        NumberStyle::RussianLower => "russianLower",
        NumberStyle::RussianUpper => "russianUpper",
        NumberStyle::Bullet => "bullet",
        NumberStyle::None => "none",
    };
    let linked = linked.map_or_else(String::new, |style| {
        format!("<{p}pStyle {p}val=\"{}\"/>", escape_attribute(style))
    });
    let mut indent = String::new();
    if let Some(start) = level.indent_start {
        indent.push_str(&format!(" {p}left=\"{start}\""));
    }
    match level.indent_first {
        Some(first) if first < 0 => indent.push_str(&format!(" {p}hanging=\"{}\"", -first)),
        Some(first) => indent.push_str(&format!(" {p}firstLine=\"{first}\"")),
        None => {}
    }
    format!(
        "<{p}lvl {p}ilvl=\"{at}\"><{p}start {p}val=\"{}\"/><{p}numFmt {p}val=\"{style}\"/>{linked}<{p}lvlText {p}val=\"{}\"/><{p}lvlJc {p}val=\"left\"/><{p}pPr><{p}ind{indent}/></{p}pPr></{p}lvl>",
        level.start,
        escape_attribute(&level.pattern)
    )
}
