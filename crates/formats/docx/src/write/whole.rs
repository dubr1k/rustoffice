//! Оформление и исправления неделимых объектов: полей и формул.

use std::ops::Range;

use ro_codecs::xml::{NodeId, XmlTree, escape_text};
use ro_opc::ns;
use ro_writer::{RevisionKind, TextFormat};

use super::edits::Edits;
use super::properties::Properties;
use crate::DocxError;
use crate::source::SourceRun;

/// Меняет оформление каждого участка внутри объекта.
pub(super) fn restyle_whole(
    tree: &XmlTree,
    prefix: &str,
    run: &SourceRun,
    format: &TextFormat,
    edits: &mut Edits,
) {
    for node in inside(tree, run).filter(|node| tree.is(*node, ns::WORD, "r")) {
        let known = tree.child(node, ns::WORD, "rPr");
        let mut properties = Properties::run(tree, prefix, known);
        properties.restyle(&run.format, format);
        match (known, tree.inner(node)) {
            (Some(known), _) => edits.replace(tree.span(known), properties.to_xml()),
            (None, Some(inner)) => edits.insert(inner.start, properties.to_xml()),
            (None, None) => {}
        }
    }
}

fn inside<'a>(tree: &'a XmlTree, run: &SourceRun) -> impl Iterator<Item = NodeId> + 'a {
    let parent = tree.parent(run.node).unwrap_or(run.node);
    let area = run.span.clone();
    tree.descendants(parent).filter(move |node| {
        let span = tree.span(*node);
        area.start <= span.start && span.end <= area.end
    })
}

/// Запись объекта для другого исправления или ссылки. Удалённый текст и код
/// поля хранятся в отдельных элементах.
pub(super) fn rewritten(
    tree: &XmlTree,
    prefix: &str,
    run: &SourceRun,
    format: &TextFormat,
    equation: Option<(Range<usize>, String)>,
) -> Result<String, DocxError> {
    let mut edits = Edits::default();
    match equation {
        Some((span, xml)) => edits.replace(span, xml),
        None => restyle_whole(tree, prefix, run, format, &mut edits),
    }
    let is_deleted = |format: &TextFormat| {
        let mark = format.revision.as_ref();
        mark.is_some_and(|mark| mark.kind == RevisionKind::Deleted)
    };
    let is_deleted = is_deleted(format);
    let names = match is_deleted {
        true => [("t", "delText"), ("instrText", "delInstrText")],
        false => [("delText", "t"), ("delInstrText", "instrText")],
    };
    let texts = inside(tree, run).filter(|node| !is_boxed(tree, run, *node));
    for node in texts {
        let mut pairs = names.iter();
        let Some((_, name)) = pairs.find(|(from, _)| tree.is(node, ns::WORD, from)) else {
            continue;
        };
        let text = escape_text(&tree.text(node));
        edits.replace(
            tree.span(node),
            format!("<{prefix}{name} xml:space=\"preserve\">{text}</{prefix}{name}>"),
        );
    }
    // Простое поле нельзя поставить внутрь исправления, составное можно.
    if format.revision.is_some() && tree.is(run.node, ns::WORD, "fldSimple") {
        unfold(tree, prefix, run.node, is_deleted, &mut edits);
    }
    let patch = edits.into_patch(run.span.start);
    let source = &tree.source()[run.span.clone()];
    patch.apply(source).map_err(|error| {
        DocxError::Package(ro_opc::OpcError::Patch {
            part: "document.xml".into(),
            error,
        })
    })
}

/// Лежит ли текст в надписи: он не часть строки, и её исправления к нему не
/// относятся.
fn is_boxed(tree: &XmlTree, run: &SourceRun, node: NodeId) -> bool {
    let mut parent = tree.parent(node);
    while let Some(node) = parent.filter(|node| tree.span(*node).start >= run.span.start) {
        if tree.is(node, ns::WORD, "txbxContent") {
            return true;
        }
        parent = tree.parent(node);
    }
    false
}

/// Заменяет теги `w:fldSimple` участками составного поля.
fn unfold(tree: &XmlTree, prefix: &str, node: NodeId, is_deleted: bool, edits: &mut Edits) {
    let code = tree.attribute_ns(node, ns::WORD, "instr");
    let code = escape_text(&code.unwrap_or_default());
    let name = if is_deleted {
        "delInstrText"
    } else {
        "instrText"
    };
    let mark = |kind: &str| {
        format!("<{prefix}r><{prefix}fldChar {prefix}fldCharType=\"{kind}\"/></{prefix}r>")
    };
    let start = format!(
        "{}<{prefix}r><{prefix}{name} xml:space=\"preserve\">{code}</{prefix}{name}></{prefix}r>{}",
        mark("begin"),
        mark("separate"),
    );
    let span = tree.span(node);
    match tree.inner(node) {
        Some(inner) => {
            edits.replace(span.start..inner.start, start);
            edits.replace(inner.end..span.end, mark("end"));
        }
        None => edits.replace(span, start + &mark("end")),
    }
}
