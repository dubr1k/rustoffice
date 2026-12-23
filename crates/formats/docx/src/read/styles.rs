use std::collections::HashSet;
use std::sync::Arc;

use ro_codecs::xml::{NodeId, XmlTree};
use ro_opc::{Package, Relationship, ns};
use ro_writer::{Style, StyleKind, StyleLook, resolve_styles};

use super::numbering::Definitions;
use super::properties::{list, paragraph_format, text_format};
use super::table_styles::TableStyles;
use super::{attribute, child_value, is_on};
use crate::DocxError;
use crate::source::Source;

/// Шрифты темы и её цвета для диаграмм.
#[derive(Debug, Default)]
pub(crate) struct Theme {
    pub shapes: Arc<ro_writer::Theme>,
    /// Наборы заливок, линий и эффектов для фигур.
    pub drawing: ro_drawing::Styles,
    major: Option<String>,
    minor: Option<String>,
}

impl Theme {
    pub fn read(package: &Package, main: &str) -> Result<Self, DocxError> {
        let Some(name) = package.related(main, "theme")? else {
            return Ok(Self::default());
        };
        if !package.contains(&name) {
            return Ok(Self::default());
        }
        let drawing = ro_drawing::Styles::read(package, main, None)?;
        let tree = package.xml(&name)?;
        let font = |group: &str| {
            let node = tree
                .descendants_named(tree.root(), ns::DRAWING, group)
                .next()?;
            let latin = tree.child(node, ns::DRAWING, "latin")?;
            let face = tree.attribute(latin, "typeface")?.into_owned();
            (!face.is_empty()).then_some(face)
        };
        Ok(Self {
            shapes: Arc::new(drawing.theme.clone()),
            drawing,
            major: font("majorFont"),
            minor: font("minorFont"),
        })
    }

    pub fn font(&self, name: &str) -> Option<String> {
        if name.starts_with("major") {
            self.major.clone()
        } else {
            self.minor.clone()
        }
    }
}

/// Стили файла и то, что нужно для их правки.
#[derive(Default)]
pub(crate) struct Styles {
    pub styles: Vec<Style>,
    pub default: Option<String>,
    pub base: StyleLook,
    /// Идентификаторы и имена стилей таблиц и списков.
    pub reserved: Vec<(String, String)>,
    /// Границы стилей таблиц.
    pub tables: TableStyles,
}

/// Читает стили и разрешает наследование вместе с общими умолчаниями.
pub(crate) fn read(tree: &XmlTree, theme: &Theme, numbering: &Definitions) -> Styles {
    let root = tree.root();
    let defaults = |group: &str, properties: &str| {
        tree.path(root, ns::WORD, &["docDefaults", group, properties])
    };
    let mut output = Styles {
        base: StyleLook {
            text: text_format(tree, defaults("rPrDefault", "rPr"), theme),
            paragraph: paragraph_format(tree, defaults("pPrDefault", "pPr")),
            ..StyleLook::default()
        },
        tables: TableStyles::read(tree),
        ..Styles::default()
    };
    let is_set = |node: NodeId, name: &str| {
        let value = attribute(tree, node, name);
        is_on(Some(value.as_deref().unwrap_or("0")))
    };
    for node in tree.children_named(root, ns::WORD, "style") {
        let Some(id) = attribute(tree, node, "styleId") else {
            continue;
        };
        let kind = match attribute(tree, node, "type").as_deref() {
            None | Some("paragraph") => StyleKind::Paragraph,
            Some("character") => StyleKind::Character,
            _ => {
                let name = child_value(tree, node, "name").unwrap_or_else(|| id.clone());
                output.reserved.push((id, name));
                continue;
            }
        };
        if kind == StyleKind::Paragraph && is_set(node, "default") {
            output.default = Some(id.clone());
        }
        let mut style = style(tree, node, id, kind, theme, numbering);
        style.is_custom = is_set(node, "customStyle");
        output.styles.push(style);
    }
    resolve_styles(&mut output.styles, &output.base);
    output
}

fn style(
    tree: &XmlTree,
    node: NodeId,
    id: String,
    kind: StyleKind,
    theme: &Theme,
    numbering: &Definitions,
) -> Style {
    let name = child_value(tree, node, "name").unwrap_or_else(|| id.clone());
    let properties = tree.child(node, ns::WORD, "pPr");
    let outline = properties
        .and_then(|node| child_value(tree, node, "outlineLvl"))
        .and_then(|value| value.parse::<u8>().ok())
        .and_then(|level| level.checked_add(1))
        .filter(|level| *level <= 9);
    let list = properties
        .and_then(|node| list(tree, node))
        .map(|(list, level)| {
            let level = level.unwrap_or_else(|| numbering.level_of_style(&list, &id));
            (list, level)
        });
    Style {
        kind,
        own: StyleLook {
            text: text_format(tree, tree.child(node, ns::WORD, "rPr"), theme),
            paragraph: paragraph_format(tree, properties),
            heading: Style::heading_of_name(&name).or(outline),
            list,
        },
        parent: child_value(tree, node, "basedOn"),
        next: child_value(tree, node, "next"),
        name,
        id,
        ..Style::default()
    }
}

/// Стили, на которые ссылаются места, не попавшие в модель: колонтитулы,
/// сноски, примечания и надписи.
pub(crate) fn shared(
    package: &Package,
    relationships: &[Relationship],
    source: &Source,
) -> Result<HashSet<String>, DocxError> {
    let mut output = HashSet::new();
    let kinds = ["header", "footer", "footnotes", "endnotes", "comments"];
    for relationship in relationships {
        let is_wanted = kinds.iter().any(|kind| relationship.is_kind(kind));
        if !is_wanted || !package.contains(&relationship.target) {
            continue;
        }
        let tree = package.xml(&relationship.target)?;
        for name in ["pStyle", "rStyle"] {
            let nodes = tree.descendants_named(tree.root(), ns::WORD, name);
            output.extend(nodes.filter_map(|node| attribute(&tree, node, "val")));
        }
    }
    let tree = &source.tree;
    let known: HashSet<NodeId> = source.paragraphs.iter().map(|known| known.node).collect();
    for name in ["pStyle", "rStyle"] {
        for node in tree.descendants_named(tree.root(), ns::WORD, name) {
            let mut owner = tree.parent(node);
            while let Some(parent) = owner.filter(|node| !tree.is(*node, ns::WORD, "p")) {
                owner = tree.parent(parent);
            }
            if owner.is_none_or(|owner| !known.contains(&owner)) {
                output.extend(attribute(tree, node, "val"));
            }
        }
    }
    Ok(output)
}
