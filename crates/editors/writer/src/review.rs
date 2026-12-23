//! Запись исправлений: удалённый текст остаётся с пометкой, набранный
//! помечается вставкой. Решает их рецензент, по одному или все сразу.

mod deletion;
mod places;
mod rebuild;
mod resolve;
mod spans;

use ro_comments::Signature;
use ro_i18n::Phrase;

pub use places::ReviewView;
pub use resolve::ReviewScope;
pub use spans::Revised;

use crate::{
    Document, EditError, Fragment, Operation, Paragraph, Position, RevisionKind, RevisionMark,
    TextFormat, WriterTransaction,
};

impl RevisionMark {
    /// Само исправление и то, поверх которого оно сделано.
    pub fn chain(&self) -> impl Iterator<Item = &RevisionMark> {
        std::iter::successors(Some(self), |mark| mark.beneath.as_deref())
    }

    /// Правка того же автора в тот же день продолжает прежнюю.
    fn continues(&self, reviewer: &Signature) -> bool {
        let day = |stamp: &str| stamp.get(..10).map(str::to_owned);
        self.author == reviewer.author && day(&self.created) == day(&reviewer.created)
    }
}

impl Paragraph {
    /// Исправления текста и конца абзаца.
    pub fn revisions(&self) -> impl Iterator<Item = &RevisionMark> {
        let runs = self.content.runs().iter();
        runs.filter_map(|run| run.format.revision.as_ref())
            .chain(self.mark.as_ref())
    }
}

pub(crate) fn is_deleted(format: &TextFormat) -> bool {
    matches!(&format.revision, Some(mark) if mark.kind == RevisionKind::Deleted)
}

impl Document {
    /// Включает или выключает запись исправлений.
    pub fn track_changes(&self, enabled: bool) -> WriterTransaction {
        let label = Phrase::new("Запись исправлений", "Track changes");
        let operations = match self.tracks_changes == enabled {
            true => Vec::new(),
            false => vec![Operation::TrackChanges(enabled)],
        };
        WriterTransaction::new(label, operations)
    }

    /// Есть ли исправления в тексте или колонтитулах.
    pub fn has_revisions(&self) -> bool {
        let all = self.paragraphs().iter().chain(self.hidden_paragraphs());
        all.into_iter().any(|p| p.revisions().next().is_some())
    }

    /// Пометка нового текста. Рядом со своей же вставкой она её продолжает.
    /// Без записи исправлений пометки нет.
    pub(crate) fn inserted_mark(&self, content: &Fragment, offset: usize) -> Option<RevisionMark> {
        if !self.tracks_changes {
            return None;
        }
        let near = [content.format_before(offset), content.format_after(offset)];
        let known = near
            .into_iter()
            .filter_map(|format| format.revision)
            .find(|mark| mark.kind == RevisionKind::Inserted && mark.continues(&self.reviewer));
        Some(known.unwrap_or_else(|| self.fresh_mark(RevisionKind::Inserted)))
    }

    fn fresh_mark(&self, kind: RevisionKind) -> RevisionMark {
        let marks = self.paragraphs().iter().flat_map(Paragraph::revisions);
        let numbers = marks
            .flat_map(RevisionMark::chain)
            .filter_map(|mark| mark.id.strip_prefix('n')?.parse::<u64>().ok());
        let number = numbers.max().unwrap_or(0).saturating_add(1);
        RevisionMark {
            id: format!("n{number}"),
            kind,
            author: self.reviewer.author.clone(),
            created: self.reviewer.created.clone(),
            beneath: None,
        }
    }

    /// Помечает отрезок удалённым и ставит новое содержимое сразу за ним.
    pub(crate) fn beside_deleted(
        &self,
        (start, end): (Position, Position),
        insert: impl FnOnce(&Document, Position) -> Result<WriterTransaction, EditError>,
    ) -> Result<WriterTransaction, EditError> {
        let deleted = self.mark_deleted(start, end)?;
        let mut document = self.clone();
        for operation in &deleted.operations {
            document.run(operation)?;
        }
        let mut edit = insert(&document, deleted.position(end))?;
        edit.operations.splice(0..0, deleted.operations);
        Ok(edit)
    }
}
