//! Правка `styles.xml`. Меняются только свойства, которые знает модель,
//! остальное содержимое стиля остаётся.

use ro_codecs::xml::{NodeId, XmlTree, escape_attribute};
use ro_opc::{Package, ns};
use ro_writer::{Document, Style, StyleKind};

use super::edits::Edits;
use super::expand;
use super::properties::Properties;
use crate::DocxError;
use crate::read::{self, attribute};

const TYPE: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml";

/// Вызывается после записи списков: стиль может ссылаться на новый.
pub(crate) fn prepare(
    package: &mut Package,
    main: &str,
    document: &Document,
) -> Result<(), DocxError> {
    let known = package
        .related(main, "styles")?
        .filter(|name| package.contains(name));
    if known.is_none() && document.styles.is_empty() {
        return Ok(());
    }
    let part = part(package, main)?;
    let original = read::read_styles(package, main)?.styles;
    let tree = package.xml(&part)?;
    let root = tree.root();
    let p = tree.prefix(root);
    let mut edits = Edits::default();
    let mut written: Vec<&str> = Vec::new();
    for node in tree.children_named(root, ns::WORD, "style") {
        let Some(id) = attribute(&tree, node, "styleId") else {
            continue;
        };
        let Some(old) = original.iter().find(|style| style.id == id) else {
            continue;
        };
        match document.style(&id) {
            None => edits.delete(tree.span(node)),
            // Второй стиль с тем же идентификатором Word не использует.
            Some(new) if written.contains(&new.id.as_str()) => {}
            Some(new) => {
                written.push(&new.id);
                if new.is_new {
                    edits.replace(tree.span(node), fresh(&tree, p, new));
                } else if !is_same(old, new) {
                    edits.replace(tree.span(node), changed(&tree, p, node, old, new));
                }
            }
        }
    }
    let added = document.styles.iter();
    let added = added.filter(|style| !written.contains(&style.id.as_str()));
    let added: String = added.map(|style| fresh(&tree, p, style)).collect();
    match tree.inner(root) {
        Some(inner) => edits.insert(inner.end, added),
        None if added.is_empty() => {}
        None => edits.replace(tree.span(root), expand(&tree, root, &added)),
    }
    package.patch(&part, edits.into_patch(0))?;
    Ok(())
}

/// Одинаково ли записаны стили. Производные свойства не сравниваются.
pub(super) fn is_same(a: &Style, b: &Style) -> bool {
    a.id == b.id
        && a.name == b.name
        && a.kind == b.kind
        && a.parent == b.parent
        && a.next == b.next
        && a.own == b.own
}

/// Часть со стилями. Если её нет, создаёт пустую.
pub(super) fn part(package: &mut Package, main: &str) -> Result<String, DocxError> {
    let known = package
        .related(main, "styles")?
        .filter(|name| package.contains(name));
    if let Some(name) = known {
        return Ok(name);
    }
    let name = (0..)
        .map(|index| match index {
            0 => "word/styles.xml".to_owned(),
            _ => format!("word/styles{index}.xml"),
        })
        .find(|name| !package.contains(name))
        .unwrap_or_default();
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:styles xmlns:w=\"{}\"></w:styles>",
        ns::WORD
    );
    package.add_part(&name, TYPE, xml.into_bytes())?;
    package.add_relationship(main, &format!("{}/styles", ns::REL), &name)?;
    Ok(name)
}

fn changed(tree: &XmlTree, p: &str, node: NodeId, old: &Style, new: &Style) -> String {
    let children = children(tree, p, Some(node), old, new);
    let body = children.inner_xml();
    match tree.inner(node) {
        Some(_) => {
            let open = &tree.source()[tree.open_tag(node)];
            format!("{open}{body}</{}>", tree.qualified_name(node))
        }
        None => expand(tree, node, &body),
    }
}

fn fresh(tree: &XmlTree, p: &str, style: &Style) -> String {
    let kind = match style.kind {
        StyleKind::Paragraph => "paragraph",
        StyleKind::Character => "character",
    };
    let mut children = children(tree, p, None, &Style::default(), style);
    children.set("qFormat", format!("<{p}qFormat/>"));
    let custom = match style.is_custom {
        true => format!(" {p}customStyle=\"1\""),
        false => String::new(),
    };
    format!(
        "<{p}style {p}type=\"{kind}\"{custom} {p}styleId=\"{}\">{}</{p}style>",
        escape_attribute(&style.id),
        children.inner_xml()
    )
}

fn children<'a>(
    tree: &'a XmlTree,
    p: &'a str,
    node: Option<NodeId>,
    old: &Style,
    new: &Style,
) -> Properties<'a> {
    let child = |name| node.and_then(|node| tree.child(node, ns::WORD, name));
    let mut children = Properties::style(tree, p, node);
    if old.name != new.name {
        children.set_value("name", Some(&new.name));
    }
    if old.parent != new.parent {
        children.set_value("basedOn", new.parent.as_deref());
    }
    if old.next != new.next {
        children.set_value("next", new.next.as_deref());
    }
    let (from, to) = (&old.own, &new.own);
    let is_same = from.paragraph == to.paragraph && from.heading == to.heading;
    if !is_same || from.list != to.list {
        let known = child("pPr");
        let mut paragraph = Properties::paragraph(tree, p, known);
        paragraph.metrics(tree, known, &from.paragraph, &to.paragraph);
        paragraph.pagination(&from.paragraph, &to.paragraph);
        if from.paragraph.alignment != to.paragraph.alignment {
            paragraph.set_alignment(to.paragraph.alignment);
        }
        if from.list != to.list {
            let list = to.list.as_ref();
            paragraph.set_list(list.map(|(list, level)| (list.as_str(), *level)));
        }
        // По уровню, а не по имени, заголовок узнают навигатор и оглавление.
        if from.heading != to.heading {
            let level = to.heading.map(|level| level.saturating_sub(1).to_string());
            paragraph.set_value("outlineLvl", level.as_deref());
        }
        children.put("pPr", paragraph.to_xml());
    }
    if from.text != to.text {
        let mut text = Properties::run(tree, p, child("rPr"));
        text.restyle(&from.text, &to.text);
        children.put("rPr", text.to_xml());
    }
    children
}
