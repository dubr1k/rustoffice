//! Запись новых исправлений.

use ro_codecs::xml::{NodeId, XmlTree, escape_attribute};
use ro_opc::ns;
use ro_writer::{RevisionKind, RevisionMark};

/// Следующий свободный номер исправления.
pub(super) fn next_number(tree: &XmlTree) -> u32 {
    let ids = ["ins", "del", "moveFrom", "moveTo", "rPrChange", "pPrChange"]
        .into_iter()
        .flat_map(|name| tree.descendants_named(tree.root(), ns::WORD, name))
        .filter_map(|node| tree.attribute_ns(node, ns::WORD, "id")?.parse::<u32>().ok());
    ids.max().map_or(1, |id| id.saturating_add(1))
}

pub(super) fn name(mark: &RevisionMark) -> &'static str {
    match mark.kind {
        RevisionKind::Inserted => "ins",
        RevisionKind::Deleted => "del",
    }
}

/// Имя элемента с автором и временем. Скобки ставит вызывающий.
fn tag(prefix: &str, mark: &RevisionMark, number: &mut u32) -> String {
    let id = *number;
    *number += 1;
    let author = escape_attribute(&mark.author);
    let mut output = format!(
        "{prefix}{} {prefix}id=\"{id}\" {prefix}author=\"{author}\"",
        name(mark)
    );
    if !mark.created.is_empty() {
        let created = escape_attribute(&mark.created);
        output.push_str(&format!(" {prefix}date=\"{created}\""));
    }
    output
}

pub(super) fn wrap(prefix: &str, mark: &RevisionMark, number: &mut u32, inner: &str) -> String {
    let tag = tag(prefix, mark, number);
    format!("<{tag}>{inner}</{prefix}{}>", name(mark))
}

/// Исправление конца абзаца внутри его `w:rPr`. Удаление стоит после вставки,
/// поверх которой оно сделано.
pub(super) fn paragraph(prefix: &str, mark: Option<&RevisionMark>, number: &mut u32) -> String {
    let mut marks: Vec<&RevisionMark> = mark.into_iter().flat_map(RevisionMark::chain).collect();
    marks.reverse();
    let tags = marks.into_iter().map(|mark| tag(prefix, mark, number));
    tags.map(|tag| format!("<{tag}/>")).collect()
}

/// Содержимое `w:rPr` абзаца без его исправлений.
pub(super) fn plain_mark(tree: &XmlTree, properties: Option<NodeId>) -> String {
    let look = properties.and_then(|node| tree.child(node, ns::WORD, "rPr"));
    let Some(look) = look else {
        return String::new();
    };
    let known = ["ins", "del", "moveFrom", "moveTo"];
    let kept = tree
        .elements(look)
        .filter(|node| !known.iter().any(|name| tree.is(*node, ns::WORD, name)));
    kept.map(|node| tree.raw(node)).collect()
}
