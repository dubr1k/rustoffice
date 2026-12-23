//! Границы обсуждаемого текста в документе.

use std::collections::HashMap;
use std::ops::Range;

use ro_codecs::xml::XmlTree;
use ro_opc::ns;
use ro_writer::{CommentId, ParagraphId};

use super::Discussion;
use crate::read::attribute;
use crate::spans::Spans;

/// Участки исходного XML под обсуждениями.
#[derive(Default)]
pub(crate) struct Ranges {
    spans: Spans<CommentId>,
    /// Сколько примечаний уже получили абзац.
    placed: usize,
    pub places: HashMap<CommentId, ParagraphId>,
}

impl Ranges {
    pub fn new(tree: &XmlTree, discussion: &Discussion) -> Self {
        let roots: HashMap<&str, CommentId> = discussion.roots().collect();
        let mut output = Self::default();
        if roots.is_empty() {
            return output;
        }
        let mut found: HashMap<CommentId, Range<usize>> = HashMap::new();
        for node in tree.descendants(tree.root()) {
            if tree.namespace(node) != ns::WORD {
                continue;
            }
            let name = tree.local_name(node);
            let is_mark = ["commentRangeStart", "commentRangeEnd", "commentReference"];
            if !is_mark.contains(&name) {
                continue;
            }
            let id = attribute(tree, node, "id");
            let Some(id) = id.and_then(|id| roots.get(id.as_str()).copied()) else {
                continue;
            };
            let at = tree.span(node).start;
            match name {
                "commentRangeStart" => {
                    found.entry(id).or_insert(at..at);
                }
                "commentRangeEnd" => {
                    // Конец без начала ничего не отмечает.
                    if let Some(range) = found.get_mut(&id).filter(|range| range.start == range.end)
                    {
                        range.end = at;
                    }
                }
                _ => {
                    found.entry(id).or_insert(at..at);
                }
            }
        }
        output.spans = Spans::new(found.into_iter().map(|(id, range)| (range, id)));
        output
    }

    /// Обсуждения текста, который начинается в этом месте.
    pub fn covering(&mut self, at: usize) -> Vec<CommentId> {
        self.spans.covering(at)
    }

    /// Прикрепляет к абзацу примечания, которые начинаются до его конца.
    pub fn paragraph(&mut self, id: ParagraphId, end: usize) {
        while let Some((range, comment)) = self.spans.items().get(self.placed) {
            if range.start >= end {
                break;
            }
            self.places.insert(*comment, id);
            self.placed += 1;
        }
    }
}
