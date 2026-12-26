//! Общие числа для строки состояния и окна статистики Writer.
mod dialog;
mod status;

use egui::{Context, Id};
use ro_session::{DocumentId, Revision};
use ro_writer::{Selection, TextStatistics, WriterSession};
use serde::{Deserialize, Serialize};

pub(crate) use dialog::Dialog;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Counters {
    page: bool,
    words: bool,
    characters: bool,
    include_notes: bool,
}

impl Default for Counters {
    fn default() -> Self {
        Self {
            page: true,
            words: true,
            characters: true,
            include_notes: true,
        }
    }
}

fn selected(session: &WriterSession) -> Option<Selection> {
    let selection = *session.selection();
    (!selection.is_caret()).then_some(selection)
}

impl Counters {
    pub(crate) fn selection(
        self,
        ctx: &Context,
        session: &WriterSession,
    ) -> Option<TextStatistics> {
        let selection = selected(session)?;
        Some(Scope::new(session, Some(selection), self.include_notes).totals(ctx, session))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Scope {
    id: DocumentId,
    revision: Revision,
    selection: Option<Selection>,
    include_notes: bool,
}

impl Scope {
    fn new(session: &WriterSession, selection: Option<Selection>, include_notes: bool) -> Self {
        Self {
            id: session.id(),
            revision: session.revision(),
            selection,
            include_notes,
        }
    }

    /// Отдельные записи для документа и выделения. При движении каретки
    /// не пересчитываем весь документ, текст в кеше не сохраняем.
    fn totals(self, ctx: &Context, session: &WriterSession) -> TextStatistics {
        let key = Id::unique(("writer-counts", self.selection.is_some()));
        if let Some((scope, stats)) = ctx.data(|d| d.get_temp::<(Self, TextStatistics)>(key))
            && scope == self
        {
            return stats;
        }
        let doc = session.model();
        let stats = if self.selection.is_none() {
            doc.whole().text_statistics(None, self.include_notes)
        } else {
            doc.text_statistics(self.selection, self.include_notes)
        };
        ctx.data_mut(|d| d.insert_temp(key, (self, stats)));
        stats
    }
}
