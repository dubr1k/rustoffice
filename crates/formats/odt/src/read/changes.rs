//! Исправления рецензентов.

use ro_codecs::xml::NodeId;
use ro_manuscript::{Paragraph, Revision, RevisionKind};

use super::{Place, Reader};

pub(super) struct Change {
    revision: Revision,
    /// Удалённый текст лежит отдельно от документа.
    removed: Option<NodeId>,
}

impl Reader<'_> {
    pub(super) fn change(&mut self, region: NodeId) {
        let part = &self.file.content;
        let id = part.attribute(region, "text:id");
        let id = id.or_else(|| part.attribute(region, "xml:id"));
        let kinds = [
            ("text:insertion", RevisionKind::Inserted),
            ("text:deletion", RevisionKind::Deleted),
        ];
        for (name, kind) in kinds {
            let (Some(id), Some(node)) = (&id, part.child(region, name)) else {
                continue;
            };
            let info = part.child(node, "office:change-info");
            let text = |name: &str| {
                let node = part.child(info?, name)?;
                Some(part.text(node).trim().to_owned())
            };
            let change = Change {
                revision: Revision {
                    kind,
                    author: text("dc:creator").unwrap_or_default(),
                    date: date(&text("dc:date").unwrap_or_default()),
                },
                removed: (kind == RevisionKind::Deleted).then_some(node),
            };
            self.changes.insert(id.clone(), change);
        }
    }

    pub(super) fn begin_change(&mut self, id: &str) {
        let change = self.changes.get(id);
        self.revision = change.map(|change| change.revision.clone());
    }

    /// Возвращает на место удалённый текст с пометкой.
    pub(super) fn removed(&mut self, place: Place<'_>, id: &str, paragraph: &mut Paragraph) {
        let Some(change) = self.changes.get(id) else {
            return;
        };
        let (revision, node) = (change.revision.clone(), change.removed);
        let Some(node) = node else {
            return;
        };
        // Удалённый внутри удалённого текст не раскрывается повторно.
        let outer = self.revision.replace(revision);
        let mut blocks = Vec::new();
        self.flow(place.inside(), node, &mut blocks);
        self.revision = outer;
        let mut is_first = true;
        for block in blocks {
            // От таблиц остаётся только пометка: в строке им нет места.
            if let ro_manuscript::Block::Paragraph(own) = block {
                if !is_first {
                    let look = own.mark.clone();
                    paragraph.push(" ", &look);
                }
                paragraph.pieces.extend(own.pieces);
                is_first = false;
            }
        }
    }
}

/// Время без долей секунды и с поясом, как в Word.
pub(super) fn date(text: &str) -> String {
    let start = text.get(..19).filter(|start| start.is_ascii());
    match start.or_else(|| text.get(..10)) {
        Some(day) if day.len() == 10 => format!("{day}T00:00:00Z"),
        Some(moment) => format!("{moment}Z"),
        None => String::new(),
    }
}
