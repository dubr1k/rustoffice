use ro_codecs::Patch;
use ro_codecs::xml::{XmlTree, escape_attribute};

use crate::content_types::append_child;
use crate::{OpcError, ns};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetMode {
    Internal,
    External,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Relationship {
    pub id: String,
    pub kind: String,
    /// Имя части для внутренних целей, исходный адрес для внешних.
    pub target: String,
    pub mode: TargetMode,
}

impl Relationship {
    pub fn is_external(&self) -> bool {
        self.mode == TargetMode::External
    }

    /// Сравнивает последнюю часть типа. Strict и Transitional различаются только началом.
    pub fn is_kind(&self, kind: &str) -> bool {
        self.kind.rsplit('/').next() == Some(kind)
    }
}

/// Часть отношений для источника. Пустое имя означает весь пакет.
pub fn part_for(source: &str) -> String {
    match source.rsplit_once('/') {
        Some((folder, file)) => format!("{folder}/_rels/{file}.rels"),
        None => format!("_rels/{source}.rels"),
    }
}

pub(crate) fn source_of(part: &str) -> String {
    let trimmed = part.strip_suffix(".rels").unwrap_or(part);
    match trimmed.rsplit_once("_rels/") {
        Some((folder, file)) => format!("{folder}{file}"),
        None => trimmed.to_owned(),
    }
}

pub(crate) fn read(tree: &XmlTree, source: &str) -> Result<Vec<Relationship>, OpcError> {
    let mut output = Vec::new();
    for node in tree.children_named(tree.root(), ns::PACKAGE_RELS, "Relationship") {
        let value = |name: &str| tree.attribute(node, name).unwrap_or_default().into_owned();
        let external = value("TargetMode") == "External";
        let target = value("Target");
        output.push(Relationship {
            id: value("Id"),
            kind: value("Type"),
            target: if external {
                target
            } else {
                resolve(source, &target)
            },
            mode: if external {
                TargetMode::External
            } else {
                TargetMode::Internal
            },
        });
    }
    Ok(output)
}

/// Отношение с целью в том виде, в каком её запишет часть `to`.
pub(crate) fn written(tree: &XmlTree, id: &str, from: &str, to: &str) -> Option<Relationship> {
    let folder = |part: &str| part.rsplit_once('/').map(|(folder, _)| folder.to_owned());
    let mut known = as_written(tree).find(|known| known.id == id)?;
    let is_free = known.is_external() || known.target.starts_with(['#', '/']);
    if !is_free && folder(from) != folder(to) {
        let place = known
            .target
            .find('#')
            .map(|at| known.target[at..].to_owned());
        let name = resolve(from, &known.target);
        known.target = relative(to, &name) + &place.unwrap_or_default();
    }
    Some(known)
}

/// Номер такого же отношения, если оно уже записано.
pub(crate) fn find_written(tree: &XmlTree, wanted: &Relationship) -> Option<String> {
    let mut known = as_written(tree);
    let same = known.find(|known| {
        (&known.kind, &known.target, known.mode) == (&wanted.kind, &wanted.target, wanted.mode)
    });
    same.map(|known| known.id)
}

fn as_written(tree: &XmlTree) -> impl Iterator<Item = Relationship> + '_ {
    let nodes = tree.children_named(tree.root(), ns::PACKAGE_RELS, "Relationship");
    nodes.map(|node| {
        let value = |name: &str| tree.attribute(node, name).unwrap_or_default().into_owned();
        Relationship {
            id: value("Id"),
            kind: value("Type"),
            target: value("Target"),
            mode: match value("TargetMode") == "External" {
                true => TargetMode::External,
                false => TargetMode::Internal,
            },
        }
    })
}

/// Свободный идентификатор отношения.
pub(crate) fn free_id(tree: &XmlTree) -> String {
    let used: Vec<String> = tree
        .elements(tree.root())
        .filter_map(|node| tree.attribute(node, "Id").map(|id| id.into_owned()))
        .collect();
    (1..)
        .map(|number| format!("rId{number}"))
        .find(|id| !used.contains(id))
        .expect("свободный номер всегда найдётся")
}

pub(crate) fn add(tree: &XmlTree, kind: &str, target: &str) -> (String, Patch) {
    let id = free_id(tree);
    let patch = insert(tree, &id, kind, target, false);
    (id, patch)
}

pub(crate) fn insert(
    tree: &XmlTree,
    id: &str,
    kind: &str,
    target: &str,
    is_external: bool,
) -> Patch {
    let mut patch = Patch::new();
    let mode = if is_external {
        " TargetMode=\"External\""
    } else {
        ""
    };
    let element = format!(
        "<{}Relationship Id=\"{}\" Type=\"{}\" Target=\"{}\"{mode}/>",
        tree.prefix(tree.root()),
        escape_attribute(id),
        escape_attribute(kind),
        escape_attribute(target)
    );
    append_child(tree, &mut patch, &element);
    patch
}

/// Убирает отношение с этим идентификатором.
pub(crate) fn drop_id(tree: &XmlTree, id: &str) -> Patch {
    let mut patch = Patch::new();
    for node in tree.children_named(tree.root(), ns::PACKAGE_RELS, "Relationship") {
        if tree.attribute(node, "Id").as_deref() == Some(id) {
            patch.delete(tree.span(node));
        }
    }
    patch
}

/// Меняет цель отношения с этим идентификатором.
pub(crate) fn redirect(tree: &XmlTree, id: &str, target: &str) -> Patch {
    let mut patch = Patch::new();
    for node in tree.children_named(tree.root(), ns::PACKAGE_RELS, "Relationship") {
        if tree.attribute(node, "Id").as_deref() == Some(id) {
            patch.set_attribute(tree, node, "Target", Some(target));
        }
    }
    patch
}

pub(crate) fn forget(tree: &XmlTree, source: &str, name: &str) -> Patch {
    let mut patch = Patch::new();
    for node in tree.children_named(tree.root(), ns::PACKAGE_RELS, "Relationship") {
        let external = tree.attribute(node, "TargetMode").as_deref() == Some("External");
        let target = tree.attribute(node, "Target").unwrap_or_default();
        if !external && resolve(source, &target).eq_ignore_ascii_case(name) {
            patch.delete(tree.span(node));
        }
    }
    patch
}

/// Переводит цель отношения в имя части. Выход выше корня пакета невозможен.
fn resolve(source: &str, target: &str) -> String {
    let target = target.split('#').next().unwrap_or_default();
    let mut segments: Vec<&str> = if target.starts_with('/') {
        Vec::new()
    } else {
        source
            .rsplit_once('/')
            .map_or(Vec::new(), |(folder, _)| folder.split('/').collect())
    };
    for segment in target.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                segments.pop();
            }
            other => segments.push(other),
        }
    }
    segments.join("/")
}

pub(crate) fn relative(source: &str, target: &str) -> String {
    let folder = source.rsplit_once('/').map_or("", |(folder, _)| folder);
    match target.strip_prefix(folder) {
        Some(rest) if folder.is_empty() => rest.to_owned(),
        Some(rest) if rest.starts_with('/') => rest[1..].to_owned(),
        _ => format!("/{target}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_targets() {
        assert_eq!(
            resolve("word/document.xml", "styles.xml"),
            "word/styles.xml"
        );
        assert_eq!(
            resolve("ppt/slides/slide1.xml", "../media/a.png"),
            "ppt/media/a.png"
        );
        assert_eq!(resolve("", "/word/document.xml"), "word/document.xml");
        assert_eq!(resolve("a/b.xml", "../../../etc/passwd"), "etc/passwd");
        assert_eq!(
            relative("xl/workbook.xml", "xl/metadata.xml"),
            "metadata.xml"
        );
        assert_eq!(
            relative("ppt/slides/s.xml", "ppt/media/a.png"),
            "/ppt/media/a.png"
        );
        assert_eq!(relative("", "word/document.xml"), "word/document.xml");
    }

    #[test]
    fn written_target_keeps_its_place() {
        let source = format!(
            "<Relationships xmlns=\"{}\"><Relationship Id=\"rId1\" Type=\"t/hyperlink\" Target=\"#note\"/><Relationship Id=\"rId2\" Type=\"t/slide\" Target=\"slide2.xml#3\"/></Relationships>",
            ns::PACKAGE_RELS
        );
        let limits = ro_codecs::Limits::default();
        let tree = XmlTree::parse("rels", source.as_bytes(), &limits).unwrap();
        let from = "ppt/slides/slide1.xml";
        let target = |id: &str, to: &str| written(&tree, id, from, to).unwrap().target;
        assert_eq!(target("rId1", "ppt/other/a.xml"), "#note");
        assert_eq!(target("rId2", "ppt/slides/slide9.xml"), "slide2.xml#3");
        assert_eq!(
            target("rId2", "ppt/other/a.xml"),
            "/ppt/slides/slide2.xml#3"
        );
        assert!(written(&tree, "rId3", from, from).is_none());
        let known = written(&tree, "rId2", from, from).unwrap();
        assert_eq!(find_written(&tree, &known).as_deref(), Some("rId2"));
    }

    #[test]
    fn maps_relationship_parts() {
        assert_eq!(part_for(""), "_rels/.rels");
        assert_eq!(
            part_for("word/document.xml"),
            "word/_rels/document.xml.rels"
        );
        assert_eq!(
            source_of("word/_rels/document.xml.rels"),
            "word/document.xml"
        );
        assert_eq!(source_of("_rels/.rels"), "");
    }
}
