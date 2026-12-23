//! Закладки документа: пара знаков с общим номером и имя у первого из них.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree, escape_attribute};
use ro_opc::{Package, ns};
use ro_writer::Document;

use crate::DocxError;
use crate::read::{self, Opened, attribute};
use crate::source::SourceParagraph;
use crate::spans::Spans;

/// Номер абзаца и смещение в нём.
type Place = (usize, usize);

struct Pair {
    name: Arc<str>,
    start: NodeId,
    end: NodeId,
}

/// Закладки в порядке начал. Повтор имени, закладка без конца и столбцы
/// таблицы пропускаются: они остаются в файле как есть.
fn pairs(tree: &XmlTree) -> Vec<Pair> {
    let mut open: HashMap<String, (Arc<str>, NodeId)> = HashMap::new();
    let mut output: Vec<Pair> = Vec::new();
    let mut names = std::collections::HashSet::new();
    for node in tree.descendants(tree.root()) {
        if tree.namespace(node) != ns::WORD {
            continue;
        }
        match tree.local_name(node) {
            "bookmarkStart" => {
                let is_column = attribute(tree, node, "colFirst").is_some();
                let name = attribute(tree, node, "name").filter(|name| !name.is_empty());
                let id = attribute(tree, node, "id");
                if let Some((id, name)) = id.zip(name.filter(|_| !is_column))
                    && names.insert(name.to_lowercase())
                {
                    open.insert(id, (name.into(), node));
                }
            }
            "bookmarkEnd" => {
                let id = attribute(tree, node, "id");
                if let Some((name, start)) = id.and_then(|id| open.remove(&id)) {
                    output.push(Pair {
                        name,
                        start,
                        end: node,
                    });
                }
            }
            _ => {}
        }
    }
    output
}

pub(crate) fn spans(tree: &XmlTree) -> Spans<Arc<str>> {
    let pairs = pairs(tree).into_iter();
    Spans::new(pairs.map(|pair| {
        let place = |node| tree.span(node).start;
        (place(pair.start)..place(pair.end), pair.name)
    }))
}

/// Отмеченный текст в номерах абзацев.
pub(crate) fn numbered(document: &Document) -> BTreeMap<Arc<str>, (Place, Place)> {
    let all = document.bookmarks();
    if all.is_empty() {
        return BTreeMap::new();
    }
    let paragraphs = document.paragraphs().iter().enumerate();
    let order: HashMap<_, _> = paragraphs
        .map(|(index, paragraph)| (paragraph.id, index))
        .collect();
    let place = |at: ro_writer::Position| Some((*order.get(&at.paragraph)?, at.offset));
    all.into_iter()
        .filter_map(|own| Some((own.name, (place(own.from)?, place(own.to)?))))
        .collect()
}

/// Ставит новые закладки, переносит сдвинувшиеся и снимает лишние. Текст к
/// этому времени уже записан, и на границах закладок кончаются участки.
pub(crate) fn place(
    package: &mut Package,
    main: &str,
    document: &Document,
    before: &[SourceParagraph],
) -> Result<(), DocxError> {
    let wanted = numbered(document);
    let was_marked = before.iter().any(|paragraph| {
        let mut runs = paragraph.runs.iter();
        runs.any(|run| !run.format.bookmarks.is_empty())
    });
    if wanted.is_empty() && !was_marked {
        return Ok(());
    }
    let Opened {
        document: written,
        source,
        ..
    } = read::read(package, main)?;
    let actual = numbered(&written);
    if wanted == actual {
        return Ok(());
    }
    let tree = &source.tree;
    let known = pairs(tree);
    let mut patch = Patch::new();
    let is_same = |name: &Arc<str>| wanted.get(name) == actual.get(name);
    // Закладка без текста сама исчезает из показа. Её знаки мешают только
    // новой закладке с тем же именем.
    for pair in &known {
        if !is_same(&pair.name) {
            patch.delete(tree.span(pair.start));
            patch.delete(tree.span(pair.end));
        }
    }
    let used = tree.descendants_named(tree.root(), ns::WORD, "bookmarkStart");
    let used = used.filter_map(|node| attribute(tree, node, "id")?.parse::<u32>().ok());
    let mut id = used.max().map_or(0, |last| last.saturating_add(1));
    let p = tree.prefix(tree.root());
    // Концы в одной точке идут раньше начал.
    let (mut closing, mut opening) = (BTreeMap::new(), BTreeMap::new());
    for (name, range) in wanted.iter().filter(|(name, _)| !is_same(name)) {
        let Some((from, to)) = edges(&source.paragraphs, *range) else {
            continue;
        };
        let name = escape_attribute(name);
        let start = format!("<{p}bookmarkStart {p}id=\"{id}\" {p}name=\"{name}\"/>");
        let end = format!("<{p}bookmarkEnd {p}id=\"{id}\"/>");
        opening
            .entry(from)
            .or_insert_with(String::new)
            .push_str(&start);
        closing.entry(to).or_insert_with(String::new).push_str(&end);
        id = id.saturating_add(1);
    }
    for (at, xml) in closing.into_iter().chain(opening) {
        patch.insert(at, xml);
    }
    package.patch(main, patch)?;
    Ok(())
}

/// Начало первого и конец последнего участка с этим текстом.
fn edges(paragraphs: &[SourceParagraph], (from, to): (Place, Place)) -> Option<(usize, usize)> {
    let first = paragraphs.get(from.0)?.runs.iter().find(|run| {
        let text = run.text();
        !text.is_empty() && from.1 < text.end
    })?;
    let last = paragraphs.get(to.0)?.runs.iter().rev().find(|run| {
        let text = run.text();
        !text.is_empty() && text.start < to.1
    })?;
    Some((first.span.start, last.span.end))
}
