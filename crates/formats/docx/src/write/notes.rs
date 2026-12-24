//! Тексты сносок. Правятся только изменённые записи, остальная часть остаётся
//! прежней.

use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree, escape_attribute, escape_text};
use ro_opc::{Package, ns};
use ro_writer::{Document, Note, NoteKind};

use crate::DocxError;
use crate::read::attribute;
use crate::read::notes::{is_regular, read_notes};

const TYPE: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml";

struct Part {
    kind: NoteKind,
    /// Имя отношения и корневого элемента.
    list: &'static str,
    item: &'static str,
}

const PARTS: [Part; 2] = [
    Part {
        kind: NoteKind::Footnote,
        list: "footnotes",
        item: "footnote",
    },
    Part {
        kind: NoteKind::Endnote,
        list: "endnotes",
        item: "endnote",
    },
];

pub(crate) fn prepare(
    package: &mut Package,
    main: &str,
    document: &Document,
) -> Result<(), DocxError> {
    for part in &PARTS {
        let wanted: Vec<&Note> = document
            .notes
            .iter()
            .filter(|note| note.kind == part.kind)
            .collect();
        let known = package
            .related(main, part.list)?
            .filter(|name| package.contains(name));
        let name = match known {
            Some(name) => name,
            None if wanted.is_empty() => continue,
            None => create(package, main, part)?,
        };
        let tree = package.xml(&name)?;
        let original = read_notes(&tree, part.kind);
        if original.iter().eq(wanted.iter().copied()) {
            continue;
        }
        let patch = changes(&tree, part, &original, &wanted)?;
        package.patch(&name, patch)?;
        let is_new = |note: &&&Note| !original.iter().any(|known| known.id == note.id);
        if wanted.iter().any(|note| is_new(&note)) {
            mark_style(package, main, part.kind)?;
        }
    }
    Ok(())
}

/// Новая часть с разделителями, которых ждёт Word.
fn create(package: &mut Package, main: &str, part: &Part) -> Result<String, DocxError> {
    let (list, item) = (part.list, part.item);
    let name = (0..)
        .map(|index| match index {
            0 => format!("word/{list}.xml"),
            _ => format!("word/{list}{index}.xml"),
        })
        .find(|name| !package.contains(name))
        .unwrap_or_default();
    let separator = |kind: &str, id: i8| {
        format!(
            "<w:{item} w:type=\"{kind}\" w:id=\"{id}\"><w:p><w:pPr><w:spacing w:after=\"0\" w:line=\"240\" w:lineRule=\"auto\"/></w:pPr><w:r><w:{kind}/></w:r></w:p></w:{item}>"
        )
    };
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:{list} xmlns:w=\"{}\">{}{}</w:{list}>",
        ns::WORD,
        separator("separator", -1),
        separator("continuationSeparator", 0)
    );
    package.add_part(&name, &format!("{TYPE}.{list}+xml"), xml.into_bytes())?;
    package.add_relationship(main, &format!("{}/{list}", ns::REL), &name)?;
    Ok(name)
}

fn changes(
    tree: &XmlTree,
    part: &Part,
    original: &[Note],
    wanted: &[&Note],
) -> Result<Patch, DocxError> {
    let root = tree.root();
    let prefix = tree.prefix(root);
    let mut patch = Patch::new();
    let nodes: Vec<(String, NodeId)> = tree
        .children_named(root, ns::WORD, part.item)
        .filter_map(|node| Some((attribute(tree, node, "id")?, node)))
        .collect();
    for (id, node) in nodes.iter().filter(|(_, node)| is_regular(tree, *node)) {
        let before = original.iter().find(|note| note.id == *id);
        match wanted.iter().find(|note| note.id == *id) {
            None => patch.replace(tree.span(*node), ""),
            Some(note) if before.is_some_and(|before| before.text != note.text) => {
                if !note.protected_citations.is_empty()
                    || before.is_some_and(|old| {
                        old.citation != note.citation || old.citation_frame != note.citation_frame
                    })
                {
                    return Err(DocxError::NotDocument(part.list.into()));
                }
                if note.citation.is_some() {
                    let result = tree
                        .descendants_named(*node, ns::WORD, "fldSimple")
                        .flat_map(|f| tree.descendants_named(f, ns::WORD, "t"))
                        .next()
                        .ok_or_else(|| DocxError::NotDocument(part.list.into()))?;
                    let (left, right) = note.citation_frame.unwrap_or_default();
                    let replacement = note
                        .text
                        .get(left..note.text.len().saturating_sub(right))
                        .ok_or_else(|| DocxError::NotDocument(part.list.into()))?;
                    let raw = tree.text(result);
                    let leading = &raw[..raw.len() - raw.trim_start().len()];
                    let trailing = &raw[raw.trim_end().len()..];
                    patch.replace(
                        tree.span(result),
                        text(
                            tree.prefix(result),
                            &format!("{leading}{replacement}{trailing}"),
                        ),
                    );
                } else {
                    rewrite(tree, *node, &note.text, &mut patch);
                }
            }
            Some(_) => {}
        }
    }
    let mut added = String::new();
    for note in wanted {
        if original.iter().any(|known| known.id == note.id) {
            continue;
        }
        if !note.protected_citations.is_empty()
            || note.citation_frame.is_some_and(|frame| frame != (0, 0))
        {
            return Err(DocxError::NotDocument(part.list.into()));
        }
        // Номер занят служебной записью: знак вёл бы на разделитель.
        if nodes.iter().any(|(id, _)| *id == note.id) {
            return Err(DocxError::NotDocument(part.list.into()));
        }
        added.push_str(&new_note(prefix, part, note));
    }
    if !added.is_empty() {
        let inner = tree
            .inner(root)
            .ok_or_else(|| DocxError::NotDocument(part.list.into()))?;
        patch.replace(inner.end..inner.end, added);
    }
    Ok(patch)
}

fn new_note(p: &str, part: &Part, note: &Note) -> String {
    let item = part.item;
    let style = escape_attribute(part.kind.mark_style().0);
    let mut lines = note.text.split('\n');
    let size = format!("<{p}rPr><{p}sz {p}val=\"20\"/><{p}szCs {p}val=\"20\"/></{p}rPr>");
    let layout = format!(
        "<{p}pPr><{p}spacing {p}after=\"0\" {p}line=\"240\" {p}lineRule=\"auto\"/></{p}pPr>"
    );
    let first = lines.next().unwrap_or_default();
    let result = format!("<{p}r>{size}{}</{p}r>", text(p, &format!(" {first}")));
    let result = match &note.citation {
        Some(code) => format!(
            r#"<{p}fldSimple {p}instr="{}">{result}</{p}fldSimple>"#,
            escape_attribute(code)
        ),
        None => result,
    };
    let mut xml = format!(
        "<{p}{item} {p}id=\"{}\"><{p}p>{layout}<{p}r><{p}rPr><{p}rStyle {p}val=\"{style}\"/></{p}rPr><{p}{item}Ref/></{p}r>{result}</{p}p>",
        escape_attribute(&note.id),
    );
    for line in lines {
        xml.push_str(&format!(
            "<{p}p>{layout}<{p}r>{size}{}</{p}r></{p}p>",
            text(p, line)
        ));
    }
    xml.push_str(&format!("</{p}{item}>"));
    xml
}

fn text(p: &str, line: &str) -> String {
    format!("<{p}t xml:space=\"preserve\">{}</{p}t>", escape_text(line))
}

/// Первая строка встаёт в первый `w:t`, оформление абзаца и знака остаётся.
/// Сложные записи помечены при чтении, их текст не меняется.
fn rewrite(tree: &XmlTree, note: NodeId, value: &str, patch: &mut Patch) {
    let p = tree.prefix(note);
    let raw = |node: Option<NodeId>| node.map(|node| tree.raw(node)).unwrap_or_default();
    let paragraphs: Vec<NodeId> = tree.children_named(note, ns::WORD, "p").collect();
    let Some(first) = paragraphs.first().copied() else {
        return;
    };
    let mut lines = value.split('\n');
    let line = lines.next().unwrap_or_default();
    let mut texts = tree.descendants_named(first, ns::WORD, "t");
    let head = texts.next();
    let properties = head
        .and_then(|node| tree.parent(node))
        .and_then(|run| tree.child(run, ns::WORD, "rPr"));
    let mut rest = String::new();
    for line in lines {
        rest.push_str(&format!(
            "<{p}p>{}<{p}r>{}{}</{p}r></{p}p>",
            raw(tree.child(first, ns::WORD, "pPr")),
            raw(properties),
            text(p, line)
        ));
    }
    match head {
        Some(node) => {
            let space = if tree.text(node).starts_with(' ') {
                " "
            } else {
                ""
            };
            patch.replace(tree.span(node), text(p, &format!("{space}{line}")));
            for other in texts {
                patch.replace(tree.span(other), "");
            }
        }
        None => {
            let run = format!("<{p}r>{}</{p}r>", text(p, &format!(" {line}")));
            match tree.inner(first) {
                Some(inner) => patch.replace(inner.end..inner.end, run),
                None => rest.insert_str(0, &format!("<{p}p>{run}</{p}p>")),
            }
        }
    }
    for other in &paragraphs[1..] {
        patch.replace(tree.span(*other), "");
    }
    let end = tree.span(first).end;
    if !rest.is_empty() {
        patch.replace(end..end, rest);
    }
}

/// Стиль знака поднимает номер над строкой.
fn mark_style(package: &mut Package, main: &str, kind: NoteKind) -> Result<(), DocxError> {
    let (id, name) = kind.mark_style();
    let style = |p: &str| {
        format!(
            "<{p}style {p}type=\"character\" {p}styleId=\"{id}\"><{p}name {p}val=\"{name}\"/><{p}rPr><{p}vertAlign {p}val=\"superscript\"/></{p}rPr></{p}style>"
        )
    };
    let part = super::styles::part(package, main)?;
    let tree = package.xml(&part)?;
    let root = tree.root();
    let exists = tree.children_named(root, ns::WORD, "style").any(|node| {
        attribute(&tree, node, "styleId").as_deref() == Some(id)
            || crate::read::child_value(&tree, node, "name")
                .is_some_and(|known| known.eq_ignore_ascii_case(name))
    });
    if exists {
        return Ok(());
    }
    let end = tree
        .inner(root)
        .ok_or_else(|| DocxError::NotDocument(part.clone()))?
        .end;
    let mut patch = Patch::new();
    patch.replace(end..end, style(tree.prefix(root)));
    package.patch(&part, patch)?;
    Ok(())
}
