//! Границы обсуждений в записанном документе. Текст к этому времени уже на
//! месте, и на границах обсуждений кончаются участки `w:r`.

use std::collections::{BTreeMap, HashMap, HashSet};

use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree, escape_attribute};
use ro_opc::{Package, ns};
use ro_writer::{CommentId, CommentRange, Document, ParagraphId};

use super::write::Written;
use crate::DocxError;
use crate::read::{Opened, attribute};
use crate::source::SourceParagraph;

const MARKS: [&str; 3] = ["commentRangeStart", "commentRangeEnd", "commentReference"];

/// Место в документе: номер абзаца и смещение.
type Place = (usize, usize);

/// Ставит границы новых обсуждений, переносит сдвинувшиеся и убирает лишние.
pub(crate) fn place(
    package: &mut Package,
    main: &str,
    written: &Written,
    document: &Document,
    opened: &Opened,
) -> Result<(), DocxError> {
    let tree = &opened.source.tree;
    let mut marks = Marks::new(tree);
    marks.drop_all(&written.removed);
    let order = order(document);
    let wanted = places(document, &order);
    let actual = places(&opened.document, &self::order(&opened.document));
    let roots: HashMap<&str, CommentId> = opened
        .source
        .comments
        .iter()
        .map(|(id, comment)| (id.as_str(), *comment))
        .collect();
    let ranges = document.comment_ranges();
    let mut outside = Vec::new();
    for (id, ids) in &written.threads {
        let Some(root) = ids.first() else { continue };
        let wanted = wanted.get(id).copied();
        let actual = roots
            .get(root.as_str())
            .and_then(|id| actual.get(id).copied());
        let is_here = marks.nodes.contains_key(root);
        let missing: Vec<&String> = ids.iter().filter(|id| !marks.has_reference(id)).collect();
        if wanted == actual && is_here {
            match (wanted, marks.reference(root)) {
                _ if missing.is_empty() => {}
                (Some(range), _) => marks.cover(&opened.source.paragraphs, range, &missing),
                (None, Some(after)) => marks.point(after, &missing),
                (None, None) => {}
            }
            continue;
        }
        let comment = document.comment(*id);
        if wanted.is_none() && !is_here && comment.is_some_and(|c| c.paragraph.is_none()) {
            outside.push(ids);
            continue;
        }
        marks.drop_all(ids);
        let all: Vec<&String> = ids.iter().collect();
        match wanted {
            Some(range) => marks.cover(&opened.source.paragraphs, range, &all),
            None => {
                // Абзац удалён вместе с текстом: примечание остаётся в начале.
                let at = comment.and_then(|comment| document.comment_place(comment, &ranges));
                let at = at.and_then(|at| order.get(&at)).copied().unwrap_or(0);
                if let Some(paragraph) = opened.source.paragraphs.get(at) {
                    marks.end(paragraph, &all);
                }
            }
        }
    }
    let patch = marks.finish();
    package.patch(main, patch)?;
    if outside.is_empty() && written.removed.is_empty() {
        return Ok(());
    }
    for kind in ["footnotes", "endnotes"] {
        let Some(name) = package
            .related(main, kind)?
            .filter(|name| package.contains(name))
        else {
            continue;
        };
        let tree = package.xml(&name)?;
        let mut marks = Marks::new(&tree);
        marks.drop_all(&written.removed);
        for ids in &outside {
            if let Some(after) = marks.reference(&ids[0]) {
                let missing = ids.iter().filter(|id| !marks.has_reference(id)).collect();
                marks.point(after, &missing);
            }
        }
        let patch = marks.finish();
        package.patch(&name, patch)?;
    }
    Ok(())
}

fn order(document: &Document) -> HashMap<ParagraphId, usize> {
    let paragraphs = document.paragraphs().iter().enumerate();
    paragraphs
        .map(|(index, paragraph)| (paragraph.id, index))
        .collect()
}

/// Обсуждаемый текст в номерах абзацев: сами абзацы двух документов разные.
pub(crate) fn numbered(document: &Document) -> BTreeMap<CommentId, (Place, Place)> {
    places(document, &order(document))
}

fn places(
    document: &Document,
    order: &HashMap<ParagraphId, usize>,
) -> BTreeMap<CommentId, (Place, Place)> {
    let number = |(from, to): CommentRange| {
        let place = |at: ro_writer::Position| Some((*order.get(&at.paragraph)?, at.offset));
        place(from).zip(place(to))
    };
    let ranges = document.comment_ranges().into_iter();
    ranges
        .filter_map(|(id, range)| Some((id, number(range)?)))
        .collect()
}

/// Знаки примечаний одной части.
struct Marks<'a> {
    tree: &'a XmlTree,
    p: &'a str,
    nodes: HashMap<String, Vec<NodeId>>,
    dropped: HashSet<NodeId>,
    /// Концы в этой точке идут раньше начал, чтобы соседние обсуждения не
    /// пересекались.
    closing: BTreeMap<usize, String>,
    opening: BTreeMap<usize, String>,
    /// Замены пустых абзацев.
    patch: Patch,
}

impl<'a> Marks<'a> {
    fn new(tree: &'a XmlTree) -> Self {
        let mut nodes: HashMap<String, Vec<NodeId>> = HashMap::new();
        for node in tree.descendants(tree.root()) {
            if tree.namespace(node) == ns::WORD
                && MARKS.contains(&tree.local_name(node))
                && let Some(id) = attribute(tree, node, "id")
            {
                nodes.entry(id).or_default().push(node);
            }
        }
        Self {
            tree,
            p: tree.prefix(tree.root()),
            nodes,
            dropped: HashSet::new(),
            closing: BTreeMap::new(),
            opening: BTreeMap::new(),
            patch: Patch::new(),
        }
    }

    fn own(&self, id: &str) -> impl Iterator<Item = NodeId> + '_ {
        let nodes = self.nodes.get(id).into_iter().flatten().copied();
        nodes.filter(|node| !self.dropped.contains(node))
    }

    fn has_reference(&self, id: &str) -> bool {
        self.reference(id).is_some()
    }

    /// Конец участка со знаком примечания.
    fn reference(&self, id: &str) -> Option<usize> {
        let mut own = self.own(id);
        let node = own.find(|node| self.tree.local_name(*node) == MARKS[2])?;
        Some(self.tree.span(self.tree.parent(node)?).end)
    }

    fn drop_all<'i>(&mut self, ids: impl IntoIterator<Item = &'i String>) {
        for id in ids {
            let nodes: Vec<NodeId> = self.own(id).collect();
            self.dropped.extend(nodes);
        }
    }

    /// Обсуждение текста. Знак встаёт за ссылкой или исправлением, в которых
    /// кончается текст.
    fn cover(
        &mut self,
        paragraphs: &[SourceParagraph],
        (from, to): (Place, Place),
        ids: &[&String],
    ) {
        let (Some(first), Some(last)) = (paragraphs.get(from.0), paragraphs.get(to.0)) else {
            return;
        };
        let start = first.runs.iter().find(|run| {
            let text = run.text();
            !text.is_empty() && from.1 < text.end
        });
        let end = last.runs.iter().rev().find(|run| {
            let text = run.text();
            !text.is_empty() && text.start < to.1
        });
        let (Some(start), Some(end)) = (start, end) else {
            return;
        };
        let after = match end.wrappers.first() {
            Some(outer) => self.tree.span(*outer).end,
            None => end.span.end,
        };
        let (start, end) = (start.span.start, end.span.end);
        for id in ids {
            let mark = self.mark("commentRangeStart", id);
            self.opening.entry(start).or_default().push_str(&mark);
            let mark = self.mark("commentRangeEnd", id);
            self.closing.entry(end).or_default().push_str(&mark);
        }
        for id in ids {
            let mark = self.reference_run(id);
            self.closing.entry(after).or_default().push_str(&mark);
        }
    }

    /// Примечание без текста.
    fn point(&mut self, at: usize, ids: &Vec<&String>) {
        let xml = self.points(ids);
        self.closing.entry(at).or_default().push_str(&xml);
    }

    fn points(&self, ids: &[&String]) -> String {
        let mark = |id: &&String| {
            let (start, end) = (
                self.mark("commentRangeStart", id),
                self.mark("commentRangeEnd", id),
            );
            format!("{start}{end}{}", self.reference_run(id))
        };
        ids.iter().map(mark).collect()
    }

    /// Примечание без текста в конце абзаца.
    fn end(&mut self, paragraph: &SourceParagraph, ids: &Vec<&String>) {
        match self.tree.inner(paragraph.node) {
            Some(inner) => self.point(inner.end, ids),
            None => {
                let xml = self.points(ids);
                let xml = crate::write::expand(self.tree, paragraph.node, &xml);
                self.patch.replace(self.tree.span(paragraph.node), xml);
            }
        }
    }

    fn mark(&self, name: &str, id: &str) -> String {
        format!("<{0}{name} {0}id=\"{1}\"/>", self.p, escape_attribute(id))
    }

    fn reference_run(&self, id: &str) -> String {
        format!("<{0}r>{1}</{0}r>", self.p, self.mark(MARKS[2], id))
    }

    fn finish(mut self) -> Patch {
        for (at, xml) in self.closing {
            self.patch.insert(at, xml);
        }
        for (at, xml) in self.opening {
            self.patch.insert(at, xml);
        }
        let mut deleted = HashSet::new();
        for node in &self.dropped {
            let run = self.tree.parent(*node).filter(|run| {
                self.tree.is(*run, ns::WORD, "r")
                    && self.tree.elements(*run).all(|child| {
                        self.dropped.contains(&child) || self.tree.is(child, ns::WORD, "rPr")
                    })
            });
            let node = run.unwrap_or(*node);
            if deleted.insert(node) {
                self.patch.delete(self.tree.span(node));
            }
        }
        self.patch
    }
}
