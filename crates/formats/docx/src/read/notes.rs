use ro_codecs::xml::{NodeId, XmlTree};
use ro_math_format::omml;
use ro_opc::ns;
use ro_writer::{Note, NoteKind};

use super::attribute;

/// Текст вложенных абзацев, по строке на абзац.
fn plain_text(tree: &XmlTree, node: NodeId) -> String {
    let paragraphs = tree.descendants_named(node, ns::WORD, "p");
    let lines: Vec<String> = paragraphs
        .map(|paragraph| {
            let mut line = String::new();
            for node in tree.descendants(paragraph) {
                match (tree.namespace(node), tree.local_name(node)) {
                    (ns::WORD, "t") => line += &tree.text(node),
                    (ns::MATH, "oMath") => line += &formula(tree, node),
                    _ => {}
                }
            }
            line
        })
        .collect();
    lines.join("\n").trim().to_owned()
}

/// Формула одной строкой: простая — знаками, остальные — записью LaTeX. Без неё
/// дробь слилась бы в одно число.
fn formula(tree: &XmlTree, node: NodeId) -> String {
    let is_line = tree
        .elements(node)
        .all(|child| tree.namespace(child) == ns::MATH && tree.local_name(child) == "r");
    match omml::read(tree, node).filter(|_| !is_line) {
        Some(equation) => equation.to_string(),
        None => {
            let texts = tree.descendants_named(node, ns::MATH, "t");
            texts.map(|text| tree.text(text)).collect()
        }
    }
}

/// Разделители сносок — служебные записи с заполненным типом.
pub(crate) fn is_regular(tree: &XmlTree, node: NodeId) -> bool {
    matches!(
        attribute(tree, node, "type").as_deref(),
        None | Some("normal")
    )
}

/// Старший номер служебной записи.
pub(crate) fn reserved(tree: &XmlTree) -> u32 {
    tree.elements(tree.root())
        .filter(|node| !is_regular(tree, *node))
        .filter_map(|node| attribute(tree, node, "id")?.parse().ok())
        .max()
        .unwrap_or(0)
}

/// Можно ли заменить текст, ничего не потеряв: только абзацы с одинаково
/// оформленным текстом после знака сноски.
fn is_simple(tree: &XmlTree, note: NodeId) -> bool {
    let named = |node: NodeId, names: &[&str]| {
        tree.namespace(node) == ns::WORD && names.contains(&tree.local_name(node))
    };
    let mut format: Option<&str> = None;
    let mut layout: Option<&str> = None;
    for (index, paragraph) in tree.elements(note).enumerate() {
        if !named(paragraph, &["p"]) {
            return false;
        }
        let properties = tree.child(paragraph, ns::WORD, "pPr");
        let own = properties.map_or("", |node| tree.raw(node));
        if *layout.get_or_insert(own) != own {
            return false;
        }
        let mut has_text = false;
        for run in tree.elements(paragraph) {
            if named(run, &["pPr", "proofErr"]) {
                continue;
            }
            if !named(run, &["r"]) {
                return false;
            }
            for piece in tree.elements(run) {
                if named(piece, &["t"]) {
                    let own = tree
                        .child(run, ns::WORD, "rPr")
                        .map_or("", |node| tree.raw(node));
                    if *format.get_or_insert(own) != own {
                        return false;
                    }
                    has_text = true;
                } else if named(piece, &["tab", "footnoteRef", "endnoteRef"]) {
                    // Знак и отступ после него стоят только в начале сноски.
                    if has_text || index > 0 {
                        return false;
                    }
                } else if !named(piece, &["rPr", "lastRenderedPageBreak"]) {
                    return false;
                }
            }
        }
    }
    true
}

/// Обновляем только одиночное поле с одним текстовым результатом.
/// Сложную сноску с чужим оформлением оставляем целиком как есть.
fn citation(tree: &XmlTree, node: NodeId, text: &str) -> Option<(String, (usize, usize))> {
    let field = tree.descendants_named(node, ns::WORD, "fldSimple").next()?;
    let code = attribute(tree, field, "instr")?;
    if !code
        .split_whitespace()
        .next()?
        .eq_ignore_ascii_case("CITATION")
        || attribute(tree, field, "fldLock").is_some()
        || tree.descendants_named(node, ns::WORD, "fldSimple").count() != 1
        || tree
            .descendants_named(node, ns::WORD, "fldChar")
            .next()
            .is_some()
        || tree
            .descendants_named(node, ns::WORD, "txbxContent")
            .next()
            .is_some()
        || tree
            .descendants_named(node, ns::MATH, "oMath")
            .next()
            .is_some()
        || tree.descendants_named(field, ns::WORD, "t").count() != 1
        || !tree.is(tree.parent(field)?, ns::WORD, "p")
        || !tree.elements(field).all(|run| {
            tree.is(run, ns::WORD, "r")
                && tree
                    .elements(run)
                    .all(|child| tree.is(child, ns::WORD, "t") || tree.is(child, ns::WORD, "rPr"))
        })
    {
        return None;
    }
    let result = tree.descendants_named(field, ns::WORD, "t").next()?;
    let value = tree.text(result);
    let value = value.trim();
    if value.is_empty() {
        return None;
    }
    // Повтор того же текста делает поиск по строке неоднозначным.
    let at = text.find(value)?;
    if text.rfind(value)? != at {
        return None;
    }
    Some((code, (at, text.len() - at - value.len())))
}

pub(crate) fn read_notes(tree: &XmlTree, kind: NoteKind) -> Vec<Note> {
    let name = match kind {
        NoteKind::Footnote => "footnote",
        NoteKind::Endnote => "endnote",
    };
    tree.children_named(tree.root(), ns::WORD, name)
        .filter(|node| is_regular(tree, *node))
        .filter_map(|node| {
            let text = plain_text(tree, node);
            let safe = citation(tree, node, &text);
            let protected_citations = if safe.is_none() {
                super::fields::citations(tree, &[node])
            } else {
                Vec::new()
            };
            let (citation, citation_frame) = safe.unzip();
            Some(Note {
                id: attribute(tree, node, "id")?,
                kind,
                text,
                citation,
                citation_frame: citation_frame.filter(|frame| *frame != (0, 0)),
                protected_citations,
                is_protected: !is_simple(tree, node),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use ro_codecs::Limits;

    use super::*;

    #[test]
    fn a_formula_stays_in_the_text_of_a_note() {
        let run = |text: &str| format!("<m:r><m:t>{text}</m:t></m:r>");
        let half = format!(
            "<m:f><m:num>{}</m:num><m:den>{}</m:den></m:f>",
            run("1"),
            run("3")
        );
        let xml = format!(
            "<w:footnotes xmlns:w=\"{}\" xmlns:m=\"{}\"><w:footnote w:id=\"1\"><w:p>\
             <w:r><w:t xml:space=\"preserve\">Для </w:t></w:r><m:oMath>{}</m:oMath>\
             <w:r><w:t xml:space=\"preserve\"> и </w:t></w:r><m:oMath>{half}</m:oMath>\
             </w:p></w:footnote></w:footnotes>",
            ns::WORD,
            ns::MATH,
            run("x∈ℝ"),
        );
        let tree = XmlTree::parse("footnotes.xml", xml.as_bytes(), &Limits::default()).unwrap();
        let notes = read_notes(&tree, NoteKind::Footnote);
        assert_eq!(notes[0].text, r"Для x∈ℝ и \frac{1}{3}");
        assert!(notes[0].is_protected);
    }
}
